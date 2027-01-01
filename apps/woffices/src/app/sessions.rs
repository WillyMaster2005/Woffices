//! Sesiones de estudio locales: instantáneas de pestañas abiertas con su estado
//! fijado y posición de lectura (`<data_dir>/study-sessions.json`).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use woffices_ui::{StudySessionAction, StudySessionItem, render_study_sessions_dialog};

use super::annotations_export::write_text_atomic;
use super::{Screen, WofficesApp};
use crate::tabs::{MAX_TABS, Tab, TabPosition};

/// Máximo de sesiones de estudio guardadas localmente.
pub(super) const MAX_STUDY_SESSIONS: usize = 24;

/// Archivo dentro de `<data_dir>` donde persisten las sesiones de estudio.
const SESSIONS_FILE: &str = "study-sessions.json";

/// Pestaña guardada dentro de una sesión de estudio.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct SavedSessionTab {
    pub(super) path: PathBuf,
    #[serde(default)]
    pub(super) page: usize,
    #[serde(default = "default_zoom")]
    pub(super) zoom: f32,
    #[serde(default)]
    pub(super) scroll: f32,
    #[serde(default)]
    pub(super) pinned: bool,
}

const fn default_zoom() -> f32 {
    1.0
}

/// Conjunto nombrado de pestañas abiertas listo para restaurarse de golpe.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct StudySession {
    pub(super) id: String,
    pub(super) name: String,
    pub(super) updated_at: String,
    #[serde(default)]
    pub(super) tabs: Vec<SavedSessionTab>,
    #[serde(default)]
    pub(super) active_index: usize,
}

/// Resultado de calcular qué pestañas restaurar desde una sesión.
pub(super) struct SessionRestorePlan {
    pub(super) tabs: Vec<Tab>,
    pub(super) active_index: usize,
    pub(super) skipped_missing: usize,
}

/// Captura el estado actual de las pestañas en una lista serializable.
pub(super) fn snapshot_tabs(tabs: &[Tab]) -> Vec<SavedSessionTab> {
    tabs.iter()
        .take(MAX_TABS)
        .map(|tab| {
            let (page, zoom, scroll) = tab
                .position
                .map_or((0, 1.0, 0.0), |pos| (pos.page, pos.zoom, pos.scroll));
            SavedSessionTab {
                path: tab.path.clone(),
                page,
                zoom,
                scroll,
                pinned: tab.pinned,
            }
        })
        .collect()
}

/// Calcula la lista final de pestañas al restaurar `session`, conservando las
/// fijadas actuales si `keep_pinned` es `true` y omitiendo rutas ausentes.
pub(super) fn plan_restore(
    current: &[Tab],
    session: &StudySession,
    keep_pinned: bool,
    restore_positions: bool,
    exists: impl Fn(&Path) -> bool,
) -> SessionRestorePlan {
    let mut tabs: Vec<Tab> = Vec::new();
    let mut skipped_missing = 0_usize;

    if keep_pinned {
        for tab in current.iter().filter(|tab| tab.pinned) {
            if tabs.len() >= MAX_TABS {
                break;
            }
            if !tabs.iter().any(|existing| existing.path == tab.path) {
                tabs.push(tab.clone());
            }
        }
    }

    let desired_active_path = session.tabs.get(session.active_index).map(|t| &t.path);
    let mut active_path: Option<PathBuf> = None;

    for saved in &session.tabs {
        if !exists(&saved.path) {
            skipped_missing += 1;
            continue;
        }
        if desired_active_path == Some(&saved.path) {
            active_path = Some(saved.path.clone());
        }
        if let Some(existing) = tabs.iter_mut().find(|t| t.path == saved.path) {
            // Ya conservada como fijada actual: respetar fijado y actualizar posición.
            if restore_positions {
                existing.position = Some(TabPosition {
                    page: saved.page,
                    zoom: saved.zoom.clamp(0.25, 4.0),
                    scroll: saved.scroll.max(0.0),
                });
            }
            continue;
        }
        if tabs.len() >= MAX_TABS {
            break;
        }
        tabs.push(Tab {
            path: saved.path.clone(),
            position: restore_positions.then_some(TabPosition {
                page: saved.page,
                zoom: saved.zoom.clamp(0.25, 4.0),
                scroll: saved.scroll.max(0.0),
            }),
            pinned: saved.pinned,
        });
    }

    // Reagrupar fijadas al inicio manteniendo el orden relativo de cada bloque.
    let mut pinned = Vec::new();
    let mut regular = Vec::new();
    for tab in tabs {
        if tab.pinned {
            pinned.push(tab);
        } else {
            regular.push(tab);
        }
    }
    pinned.extend(regular);
    let active_index = active_path
        .and_then(|path| pinned.iter().position(|t| t.path == path))
        .unwrap_or(0);

    SessionRestorePlan {
        tabs: pinned,
        active_index,
        skipped_missing,
    }
}

/// Carga las sesiones guardadas desde `<data_dir>/study-sessions.json`.
/// Si el archivo no existe o está dañado, devuelve una lista vacía sin fallar.
pub(super) fn load_sessions(data_dir: &Path) -> Vec<StudySession> {
    let path = data_dir.join(SESSIONS_FILE);
    let Ok(raw) = std::fs::read_to_string(&path) else {
        return Vec::new();
    };
    let mut sessions: Vec<StudySession> = serde_json::from_str(&raw).unwrap_or_default();
    sessions.retain(|session| !session.name.trim().is_empty() && !session.tabs.is_empty());
    sessions.truncate(MAX_STUDY_SESSIONS);
    sessions
}

/// Persiste las sesiones de forma atómica en `<data_dir>/study-sessions.json`.
pub(super) fn save_sessions(data_dir: &Path, sessions: &[StudySession]) -> std::io::Result<()> {
    std::fs::create_dir_all(data_dir)?;
    let path = data_dir.join(SESSIONS_FILE);
    let encoded = serde_json::to_string_pretty(sessions)
        .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, err))?;
    write_text_atomic(&path, &encoded)
}

/// Proyección de solo lectura de las sesiones guardadas para `woffices-ui`.
pub(super) fn session_items(sessions: &[StudySession]) -> Vec<StudySessionItem<'_>> {
    sessions
        .iter()
        .map(|session| StudySessionItem {
            id: session.id.as_str(),
            name: session.name.as_str(),
            updated_at: session.updated_at.as_str(),
            tab_count: session.tabs.len(),
            pinned_count: session.tabs.iter().filter(|tab| tab.pinned).count(),
        })
        .collect()
}

impl WofficesApp {
    /// Dibuja el diálogo modal de sesiones de estudio y ejecuta la acción elegida.
    pub(super) fn render_study_sessions_overlay(&mut self, ctx: &eframe::egui::Context) {
        if !self.overlays.study_sessions.open {
            return;
        }
        let action = {
            let items = session_items(&self.study_sessions);
            render_study_sessions_dialog(
                ctx,
                &mut self.overlays.study_sessions,
                &items,
                self.tabs.len(),
            )
        };
        let Some(action) = action else {
            return;
        };
        match action {
            StudySessionAction::SaveNew(name) => self.save_new_study_session(&name),
            StudySessionAction::Restore { id, keep_pinned } => {
                self.restore_study_session(&id, keep_pinned);
                self.overlays.study_sessions.close();
            }
            StudySessionAction::Overwrite(id) => self.overwrite_study_session(&id),
            StudySessionAction::Rename { id, name } => self.rename_study_session(&id, &name),
            StudySessionAction::Delete(id) => self.delete_study_session(&id),
        }
    }

    pub(super) fn save_new_study_session(&mut self, name: &str) {
        let trimmed = name.trim();
        if trimmed.is_empty() || self.tabs.is_empty() {
            return;
        }
        if self.screen == Screen::Reader {
            self.remember_position();
        }
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let session = StudySession {
            id: format!("sess-{stamp}"),
            name: trimmed.to_owned(),
            updated_at: crate::clock::now_rfc3339(),
            tabs: snapshot_tabs(self.tabs.items()),
            active_index: self.tabs.active_index(),
        };
        self.study_sessions.insert(0, session);
        self.study_sessions.truncate(MAX_STUDY_SESSIONS);
        self.persist_study_sessions();
        self.show_toast(if woffices_ui::is_english() {
            format!("Session saved: {trimmed}")
        } else {
            format!("Sesión guardada: {trimmed}")
        });
    }

    pub(super) fn overwrite_study_session(&mut self, id: &str) {
        if self.tabs.is_empty() {
            return;
        }
        if self.screen == Screen::Reader {
            self.remember_position();
        }
        let Some(session) = self.study_sessions.iter_mut().find(|s| s.id == id) else {
            return;
        };
        session.tabs = snapshot_tabs(self.tabs.items());
        session.active_index = self.tabs.active_index();
        session.updated_at = crate::clock::now_rfc3339();
        let name = session.name.clone();
        self.persist_study_sessions();
        self.show_toast(if woffices_ui::is_english() {
            format!("Session updated: {name}")
        } else {
            format!("Sesión actualizada: {name}")
        });
    }

    pub(super) fn rename_study_session(&mut self, id: &str, name: &str) {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return;
        }
        if let Some(session) = self.study_sessions.iter_mut().find(|s| s.id == id) {
            session.name = trimmed.to_owned();
            session.updated_at = crate::clock::now_rfc3339();
            self.persist_study_sessions();
        }
    }

    pub(super) fn delete_study_session(&mut self, id: &str) {
        let before = self.study_sessions.len();
        self.study_sessions.retain(|s| s.id != id);
        if self.study_sessions.len() != before {
            self.persist_study_sessions();
        }
    }

    pub(super) fn restore_study_session(&mut self, id: &str, keep_pinned: bool) {
        if self.edit_draft.is_dirty() {
            self.show_toast(woffices_ui::tr(
                "Guarda o descarta los cambios activos antes de cambiar de sesión.",
                "Save or discard active edits before switching sessions.",
            ));
            return;
        }
        let Some(session) = self.study_sessions.iter().find(|s| s.id == id).cloned() else {
            return;
        };
        if self.screen == Screen::Reader {
            self.save_reading_state();
            self.remember_position();
        }
        if self.screen == Screen::Settings {
            self.flush_settings();
        }
        let plan = plan_restore(
            self.tabs.items(),
            &session,
            keep_pinned,
            self.config.reader.restore_position,
            |path| path.is_file(),
        );
        if plan.tabs.is_empty() {
            self.show_toast(woffices_ui::tr(
                "Ninguno de los PDFs de esa sesión existe ya en disco.",
                "None of the PDFs in that session exist on disk anymore.",
            ));
            return;
        }
        self.tabs.replace_all(plan.tabs, plan.active_index);
        self.persist_tabs();
        if let Some(active) = self.tabs.active() {
            let path = active.path.clone();
            let restore = active.position.map(|pos| (pos.page, pos.zoom, pos.scroll));
            self.load_active(&path, restore);
        }
        if plan.skipped_missing > 0 {
            let skipped = plan.skipped_missing;
            self.show_toast(if woffices_ui::is_english() {
                format!(
                    "Session «{}» opened ({skipped} missing skipped)",
                    session.name
                )
            } else {
                format!(
                    "Sesión «{}» abierta ({skipped} faltantes omitidos)",
                    session.name
                )
            });
        } else {
            self.show_toast(if woffices_ui::is_english() {
                format!("Session «{}» opened", session.name)
            } else {
                format!("Sesión «{}» abierta", session.name)
            });
        }
    }

    fn persist_study_sessions(&mut self) {
        self.study_sessions_version = self.study_sessions_version.wrapping_add(1);
        if let Err(err) = save_sessions(&self.data_dir, &self.study_sessions) {
            self.show_toast(if woffices_ui::is_english() {
                format!("Could not save sessions: {err}")
            } else {
                format!("No se pudieron guardar las sesiones: {err}")
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(name: &str) -> PathBuf {
        PathBuf::from(format!("C:/docs/{name}.pdf"))
    }

    #[test]
    fn plan_restore_keeps_pinned_skips_missing_and_restores_positions() {
        let current = vec![Tab::new_pinned(p("ref")), Tab::new(p("temp"))];
        let session = StudySession {
            id: "s1".to_owned(),
            name: "Auditoría".to_owned(),
            updated_at: "2026-12-31T00:00:00Z".to_owned(),
            tabs: vec![
                SavedSessionTab {
                    path: p("gone"),
                    page: 3,
                    zoom: 1.0,
                    scroll: 0.0,
                    pinned: false,
                },
                SavedSessionTab {
                    path: p("tema1"),
                    page: 7,
                    zoom: 1.25,
                    scroll: 40.0,
                    pinned: true,
                },
                SavedSessionTab {
                    path: p("tema2"),
                    page: 2,
                    zoom: 1.0,
                    scroll: 12.0,
                    pinned: false,
                },
            ],
            active_index: 2,
        };

        let plan = plan_restore(&current, &session, true, true, |path| path != p("gone"));
        assert_eq!(plan.skipped_missing, 1);
        let paths: Vec<PathBuf> = plan.tabs.iter().map(|t| t.path.clone()).collect();
        assert_eq!(paths, vec![p("ref"), p("tema1"), p("tema2")]);
        assert!(plan.tabs[0].pinned);
        assert!(plan.tabs[1].pinned);
        assert!(!plan.tabs[2].pinned);
        assert_eq!(plan.active_index, 2);
        assert_eq!(plan.tabs[1].position.map(|pos| pos.page), Some(7));
    }

    #[test]
    fn sessions_round_trip_atomically() {
        let dir =
            std::env::temp_dir().join(format!("woffices_sessions_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let sample = vec![StudySession {
            id: "s1".to_owned(),
            name: "Repaso".to_owned(),
            updated_at: "2026-12-31T12:00:00Z".to_owned(),
            tabs: snapshot_tabs(&[Tab {
                path: p("libro"),
                position: Some(TabPosition {
                    page: 4,
                    zoom: 1.1,
                    scroll: 10.0,
                }),
                pinned: true,
            }]),
            active_index: 0,
        }];
        save_sessions(&dir, &sample).expect("save sessions");
        let loaded = load_sessions(&dir);
        assert_eq!(loaded, sample);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
