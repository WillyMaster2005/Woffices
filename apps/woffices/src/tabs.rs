//! Pestañas del lector.
//!
//! Solo hay un documento abierto a la vez en el worker de PDFium, así que una
//! pestaña guarda lo mínimo para volver a abrir su archivo y la posición de
//! lectura. Al cambiar de pestaña, la app guarda la posición de la actual y
//! limpia sus texturas antes de abrir la siguiente.

use std::path::PathBuf;

/// Pestañas abiertas a la vez, para que un `config.toml` editado a mano no
/// llene la interfaz de pestañas.
pub const MAX_TABS: usize = 20;

/// Pestañas cerradas recordadas en sesión para `Ctrl+Shift+T`.
pub const MAX_CLOSED_TABS: usize = 12;

/// Entradas máximas conservadas por pila de historial de saltos.
pub const MAX_JUMP_HISTORY: usize = 64;

/// Posición exacta del lector registrada antes de un salto explícito.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct JumpPoint {
    /// Página (base 0).
    pub page: usize,
    /// Desplazamiento vertical en puntos de pantalla.
    pub scroll_y: f32,
}

/// Pila acotada de navegación atrás/adelante (`Alt+←` / `Alt+→`).
#[derive(Clone, Debug, Default)]
pub struct JumpHistory {
    back: Vec<JumpPoint>,
    forward: Vec<JumpPoint>,
}

impl JumpHistory {
    /// Registra la posición previa antes de ejecutar un salto explícito.
    pub fn push(&mut self, point: JumpPoint) {
        if let Some(last) = self.back.last()
            && last.page == point.page
            && (last.scroll_y - point.scroll_y).abs() < 2.0
        {
            return;
        }
        self.back.push(point);
        if self.back.len() > MAX_JUMP_HISTORY {
            let overflow = self.back.len() - MAX_JUMP_HISTORY;
            self.back.drain(..overflow);
        }
        self.forward.clear();
    }

    /// Retrocede al punto anterior guardando `current` en la pila `forward`.
    pub fn go_back(&mut self, current: JumpPoint) -> Option<JumpPoint> {
        let target = self.back.pop()?;
        self.forward.push(current);
        if self.forward.len() > MAX_JUMP_HISTORY {
            let overflow = self.forward.len() - MAX_JUMP_HISTORY;
            self.forward.drain(..overflow);
        }
        Some(target)
    }

    /// Avanza al punto siguiente guardando `current` en la pila `back`.
    pub fn go_forward(&mut self, current: JumpPoint) -> Option<JumpPoint> {
        let target = self.forward.pop()?;
        self.back.push(current);
        if self.back.len() > MAX_JUMP_HISTORY {
            let overflow = self.back.len() - MAX_JUMP_HISTORY;
            self.back.drain(..overflow);
        }
        Some(target)
    }

    /// `true` si hay al menos un punto anterior.
    #[must_use]
    pub fn can_go_back(&self) -> bool {
        !self.back.is_empty()
    }

    /// `true` si hay al menos un punto siguiente.
    #[must_use]
    pub fn can_go_forward(&self) -> bool {
        !self.forward.is_empty()
    }

    /// Limpia ambas pilas de historial.
    pub fn clear(&mut self) {
        self.back.clear();
        self.forward.clear();
    }
}

/// Posición de lectura dentro de una pestaña.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct TabPosition {
    /// Página, desde cero.
    pub page: usize,
    pub zoom: f32,
    pub scroll: f32,
}

/// Documento abierto en una pestaña.
#[derive(Clone, PartialEq, Debug)]
pub struct Tab {
    pub path: PathBuf,
    /// Última posición conocida; `None` si aún no se abrió.
    pub position: Option<TabPosition>,
}

impl Tab {
    /// Pestaña cerrada, sin posición guardada.
    #[must_use]
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            position: None,
        }
    }

    /// Nombre corto para la pestaña: el archivo sin la carpeta.
    #[must_use]
    pub fn title(&self) -> String {
        self.path
            .file_name()
            .and_then(|name| name.to_str())
            .map(str::to_string)
            .unwrap_or_else(|| self.path.display().to_string())
    }
}

/// Lista de pestañas y cuál está activa.
#[derive(Clone, Debug, Default)]
pub struct Tabs {
    items: Vec<Tab>,
    active: usize,
    /// Pila LIFO acotada de pestañas cerradas en esta sesión (`Ctrl+Shift+T`).
    closed: Vec<Tab>,
}

impl Tabs {
    /// Lista a partir de rutas, sin repetir y sin pasar del tope. Las rutas
    /// ausentes las descarta quien llama.
    #[must_use]
    pub fn from_paths(paths: impl IntoIterator<Item = PathBuf>) -> Self {
        let mut list = Self::default();
        for path in paths {
            list.push(Tab::new(path));
        }
        list.active = 0;
        list
    }

    #[must_use]
    pub fn items(&self) -> &[Tab] {
        &self.items
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.items.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Índice de la pestaña activa. Sin pestañas devuelve 0.
    #[must_use]
    pub fn active_index(&self) -> usize {
        self.active
    }

    #[must_use]
    pub fn active(&self) -> Option<&Tab> {
        self.items.get(self.active)
    }

    pub fn active_mut(&mut self) -> Option<&mut Tab> {
        self.items.get_mut(self.active)
    }

    /// Añade una pestaña al final y la activa. Devuelve `None` si ya está en la
    /// lista o se alcanzó el tope.
    pub fn push(&mut self, tab: Tab) -> Option<usize> {
        if self.items.len() >= MAX_TABS || self.items.iter().any(|open| open.path == tab.path) {
            return None;
        }
        self.items.push(tab);
        self.active = self.items.len() - 1;
        Some(self.active)
    }

    /// Cambia la pestaña activa. Devuelve `false` si el índice no existe o ya
    /// era la activa.
    pub fn set_active(&mut self, index: usize) -> bool {
        if index >= self.items.len() || index == self.active {
            return false;
        }
        self.active = index;
        true
    }

    /// Cierra una pestaña y devuelve cuál queda activa, si queda alguna.
    ///
    /// Al cerrar la activa pasa a ocupar su lugar la siguiente, o la anterior
    /// si era la última.
    pub fn close(&mut self, index: usize) -> Option<usize> {
        if index >= self.items.len() {
            return None;
        }
        let removed = self.items.remove(index);
        self.record_closed(removed);
        if self.items.is_empty() {
            self.active = 0;
            return None;
        }
        if index < self.active {
            self.active -= 1;
        } else if index == self.active {
            self.active = self.active.min(self.items.len() - 1);
        }
        Some(self.active)
    }

    fn record_closed(&mut self, tab: Tab) {
        self.closed.retain(|entry| entry.path != tab.path);
        self.closed.push(tab);
        if self.closed.len() > MAX_CLOSED_TABS {
            let overflow = self.closed.len() - MAX_CLOSED_TABS;
            self.closed.drain(..overflow);
        }
    }

    /// Extrae la última pestaña cerrada en esta sesión (LIFO).
    pub fn take_last_closed(&mut self) -> Option<Tab> {
        self.closed.pop()
    }

    /// `true` si hay al menos una pestaña cerrada recuperable con `Ctrl+Shift+T`.
    #[must_use]
    pub fn can_reopen_closed(&self) -> bool {
        !self.closed.is_empty()
    }

    /// Mueve una pestaña de `from` a `to`, manteniendo activa la misma hoja.
    pub fn move_tab(&mut self, from: usize, to: usize) -> bool {
        if from >= self.items.len() || to >= self.items.len() || from == to {
            return false;
        }
        let tab = self.items.remove(from);
        self.items.insert(to, tab);
        if self.active == from {
            self.active = to;
        } else if from < self.active && self.active <= to {
            self.active -= 1;
        } else if to <= self.active && self.active < from {
            self.active += 1;
        }
        true
    }

    /// Reemplaza la pestaña activa por otra; si no hay ninguna, la añade.
    pub fn replace_active(&mut self, tab: Tab) {
        if self.items.is_empty() {
            self.items.push(tab);
            self.active = 0;
            return;
        }
        if let Some(slot) = self.items.get_mut(self.active) {
            *slot = tab;
        }
    }

    /// Rutas en orden, para guardarlas en la configuración.
    #[must_use]
    pub fn paths(&self) -> Vec<PathBuf> {
        self.items.iter().map(|tab| tab.path.clone()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::{MAX_TABS, Tab, Tabs};
    use std::path::PathBuf;

    fn path(name: &str) -> PathBuf {
        PathBuf::from(format!("C:/docs/{name}.pdf"))
    }

    fn tabs(names: &[&str]) -> Tabs {
        Tabs::from_paths(names.iter().map(|name| path(name)))
    }

    fn push_and_reopen_helper(tabs: &mut Tabs) {
        tabs.close(0);
    }

    #[test]
    fn move_tab_reorders_items_and_keeps_active_document() {
        let mut list = tabs(&["a", "b", "c", "d"]);
        list.set_active(1); // "b"
        assert!(list.move_tab(1, 3));
        assert_eq!(
            list.paths(),
            vec![path("a"), path("c"), path("d"), path("b")]
        );
        assert_eq!(list.active_index(), 3);

        assert!(list.move_tab(0, 2));
        assert_eq!(
            list.paths(),
            vec![path("c"), path("d"), path("a"), path("b")]
        );
        assert_eq!(list.active_index(), 3);

        assert!(list.move_tab(3, 1));
        assert_eq!(
            list.paths(),
            vec![path("c"), path("b"), path("d"), path("a")]
        );
        assert_eq!(list.active_index(), 1);

        assert!(!list.move_tab(1, 1));
        assert!(!list.move_tab(9, 0));
    }

    #[test]
    fn closing_tabs_records_history_and_reopens_lifo_with_cap() {
        let mut list = Tabs::from_paths(
            (0..=super::MAX_CLOSED_TABS + 2).map(|i| PathBuf::from(format!("C:/docs/t{i}.pdf"))),
        );
        while !list.is_empty() {
            push_and_reopen_helper(&mut list);
        }
        assert!(list.can_reopen_closed());
        let mut reopened = Vec::new();
        while let Some(tab) = list.take_last_closed() {
            reopened.push(tab.title());
        }
        assert_eq!(reopened.len(), super::MAX_CLOSED_TABS);
        assert_eq!(reopened[0], format!("t{}.pdf", super::MAX_CLOSED_TABS + 2));
        assert!(!list.can_reopen_closed());
    }

    #[test]
    fn pushes_and_activates_in_order() {
        let mut list = tabs(&["a", "b"]);
        assert_eq!(list.len(), 2);
        assert_eq!(list.active_index(), 0);

        assert_eq!(list.push(Tab::new(path("c"))), Some(2));
        assert_eq!(list.active_index(), 2);
        // Repetir la misma ruta no crea otra pestaña.
        assert_eq!(list.push(Tab::new(path("a"))), None);
        assert_eq!(list.len(), 3);
        assert_eq!(list.paths(), vec![path("a"), path("b"), path("c")]);
    }

    #[test]
    fn closes_the_active_tab_and_picks_a_neighbour() {
        let mut list = tabs(&["a", "b", "c"]);
        list.set_active(1);
        assert_eq!(list.close(1), Some(1));
        assert_eq!(list.active().map(|tab| tab.path.clone()), Some(path("c")));
        assert_eq!(list.len(), 2);
    }

    #[test]
    fn closing_the_last_tab_leaves_the_previous_one_active() {
        let mut list = tabs(&["a", "b"]);
        list.set_active(1);
        assert_eq!(list.close(1), Some(0));
        assert_eq!(list.active_index(), 0);
        assert_eq!(list.paths(), vec![path("a")]);
    }

    #[test]
    fn closing_a_tab_before_the_active_one_keeps_the_same_document() {
        let mut list = tabs(&["a", "b", "c"]);
        list.set_active(2);
        assert_eq!(list.close(0), Some(1));
        assert_eq!(list.active().map(|tab| tab.path.clone()), Some(path("c")));
    }

    #[test]
    fn closing_the_only_tab_empties_the_list() {
        let mut list = tabs(&["a"]);
        assert_eq!(list.close(0), None);
        assert!(list.is_empty());
        assert_eq!(list.active_index(), 0);
        assert_eq!(list.close(0), None);
    }

    #[test]
    fn invalid_indexes_do_not_change_the_active_tab() {
        let mut list = tabs(&["a"]);
        assert!(!list.set_active(3));
        assert!(!list.set_active(0));
        assert_eq!(list.close(9), None);
        assert_eq!(list.active_index(), 0);
    }

    #[test]
    fn replace_active_keeps_the_position_free() {
        let mut list = tabs(&["a"]);
        list.replace_active(Tab::new(path("b")));
        assert_eq!(list.paths(), vec![path("b")]);
        assert_eq!(list.active().and_then(|tab| tab.position), None);

        let mut empty = Tabs::default();
        empty.replace_active(Tab::new(path("z")));
        assert_eq!(empty.len(), 1);
        assert_eq!(empty.active_index(), 0);
    }

    #[test]
    fn repeated_paths_and_the_cap_are_respected() {
        let names: Vec<String> = (0..MAX_TABS + 5).map(|index| format!("d{index}")).collect();
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        let list = tabs(&refs);
        assert_eq!(list.len(), MAX_TABS);
    }

    #[test]
    fn jump_history_supports_back_forward_truncation_and_cap() {
        use super::{JumpHistory, JumpPoint, MAX_JUMP_HISTORY};

        let mut history = JumpHistory::default();
        assert!(!history.can_go_back());
        assert!(!history.can_go_forward());

        history.push(JumpPoint {
            page: 0,
            scroll_y: 0.0,
        });
        // Ignora duplicado casi idéntico.
        history.push(JumpPoint {
            page: 0,
            scroll_y: 1.0,
        });
        history.push(JumpPoint {
            page: 5,
            scroll_y: 250.0,
        });

        let back1 = history
            .go_back(JumpPoint {
                page: 12,
                scroll_y: 800.0,
            })
            .expect("back1");
        assert_eq!(back1.page, 5);
        assert!(history.can_go_forward());

        let fwd = history
            .go_forward(JumpPoint {
                page: 5,
                scroll_y: 250.0,
            })
            .expect("fwd");
        assert_eq!(fwd.page, 12);
        assert!(!history.can_go_forward());

        // Nuevo salto tras retroceder limpia `forward`.
        let _ = history.go_back(JumpPoint {
            page: 12,
            scroll_y: 800.0,
        });
        assert!(history.can_go_forward());
        history.push(JumpPoint {
            page: 8,
            scroll_y: 40.0,
        });
        assert!(!history.can_go_forward());

        for p in 0..(MAX_JUMP_HISTORY + 10) {
            history.push(JumpPoint {
                page: p,
                scroll_y: 0.0,
            });
        }
        let mut count = 0;
        while history
            .go_back(JumpPoint {
                page: 999,
                scroll_y: 0.0,
            })
            .is_some()
        {
            count += 1;
        }
        assert_eq!(count, MAX_JUMP_HISTORY);
    }
}
