//! Funciones puras y ayudas de catálogo, importación, filtros y ajustes.

use super::*;

/// Atajos que atiende la biblioteca.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LibraryShortcut {
    Import,
    Grid,
    List,
    OpenSelected,
    QuickLook,
    CloseDetails,
    SelectAll,
}

/// Traduce una tecla pulsada a una acción de la biblioteca.
///
/// Con el foco en un campo de texto, `Enter` y `Esc` son del campo: no producen
/// acción. Las combinaciones con `Ctrl` siguen activas mientras se escribe.
#[must_use]
pub(crate) fn library_shortcut(
    key: egui::Key,
    modifiers: egui::Modifiers,
    editing: bool,
) -> Option<LibraryShortcut> {
    if modifiers.ctrl {
        return match key {
            egui::Key::O => Some(LibraryShortcut::Import),
            egui::Key::Num1 => Some(LibraryShortcut::Grid),
            egui::Key::Num2 => Some(LibraryShortcut::List),
            egui::Key::A if !editing => Some(LibraryShortcut::SelectAll),
            _ => None,
        };
    }
    if editing {
        return None;
    }
    match key {
        egui::Key::Enter => Some(LibraryShortcut::OpenSelected),
        egui::Key::Space => Some(LibraryShortcut::QuickLook),
        egui::Key::Escape => Some(LibraryShortcut::CloseDetails),
        _ => None,
    }
}

/// Trabajo de fondo en curso.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Worker {
    Idle,
    Importing,
    Reconciling,
}

/// Error tipado de las tareas de importación y reconciliación en segundo plano.
#[derive(Debug, thiserror::Error)]
pub(crate) enum LibraryTaskError {
    #[error("{0}")]
    Import(#[from] woffices_import::ImportError),
    #[error("{0}")]
    Store(#[from] StoreError),
}

/// Evento que envían los hilos de importación y de reconciliación.
pub(super) enum ImportEvent {
    Imported(Result<ImportSummary, LibraryTaskError>),
    Reconciled(Result<ReconcileSummary, LibraryTaskError>),
}

/// Resumen de una pasada de importación para la barra de estado.
#[derive(Default)]
pub(crate) struct ImportSummary {
    pub(super) added: usize,
    pub(super) updated: usize,
    pub(super) duplicates: usize,
    pub(super) unchanged: usize,
    pub(super) added_paths: Vec<PathBuf>,
    pub(super) changed_ids: Vec<String>,
}

impl ImportSummary {
    pub(crate) fn message(&self) -> String {
        messages::import_summary(self.added, self.updated, self.duplicates, self.unchanged)
    }
}

/// Resumen de una pasada de reconciliación para la barra de estado.
#[derive(Default)]
pub(crate) struct ReconcileSummary {
    pub(super) added: usize,
    pub(super) updated: usize,
    pub(super) missing: usize,
    pub(super) moved: usize,
    pub(super) stale: usize,
    pub(super) added_paths: Vec<PathBuf>,
    pub(super) changed_ids: Vec<String>,
}

impl ReconcileSummary {
    pub(crate) fn message(&self) -> String {
        messages::reconcile_summary(
            self.added,
            self.updated,
            self.moved,
            self.missing,
            self.stale,
        )
    }
}

pub(super) fn open_catalog(path: &Path) -> (Option<Arc<CatalogStore>>, Option<String>) {
    match CatalogStore::open(path) {
        Ok(store) => (Some(Arc::new(store)), None),
        Err(error) => (None, Some(error.to_string())),
    }
}

/// Proyecta la configuración a lo que la pantalla de Ajustes puede editar.
pub(super) fn settings_from_config(config: &Config) -> SettingsModel {
    SettingsModel {
        page_theme: config.ui.page_theme.reader_theme(),
        preserve_images_in_dark: config.ui.preserve_images_in_dark,
        preserve_images_in_sepia: config.ui.preserve_images_in_sepia,
        ui_theme: ui_theme_preference(config.ui.theme),
        ui_font: ui_font_preference(config.ui.font),
        language: language_preference(config.ui.language),
        accent: config.ui.accent.accent_preset(),
        density: density_preference(config.ui.density),
        start_view: start_view_preference(config.ui.start_view),
        zoom: match config.reader.default_zoom {
            ZoomMode::FitWidth => ZoomPreference::FitWidth,
            ZoomMode::FitPage => ZoomPreference::FitPage,
            ZoomMode::Numeric => ZoomPreference::ActualSize,
        },
        scan_on_startup: config.library.scan_on_startup,
        watch_folders: config.ingest.watch,
        ingest_paused: config.ingest.paused,
        notify_new_pdfs: config.ingest.notify_new_pdfs,
        rescan_minutes: config.library.rescan_interval_minutes,
        roots: config
            .library
            .roots
            .iter()
            .map(|root| root.display().to_string())
            .collect(),
        exclude_patterns: config.library.exclude.clone(),
        reduce_motion: config.ui.reduce_motion,
        ocr_engine: ocr_engine_ui_preference(config.ocr.engine),
        ocr_language: config.ocr.language.clone(),
        ocr_tesseract_path: config
            .ocr
            .tesseract_path
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_default(),
        ocr_dpi: config.ocr.dpi,
        ocr_auto_queue: config.ocr.auto_queue_scanned,
    }
}

pub(super) const fn ocr_engine_ui_preference(
    pref: crate::config::OcrEnginePreference,
) -> woffices_ui::OcrEngineUiPreference {
    match pref {
        crate::config::OcrEnginePreference::Auto => woffices_ui::OcrEngineUiPreference::Auto,
        crate::config::OcrEnginePreference::Windows => woffices_ui::OcrEngineUiPreference::Windows,
        crate::config::OcrEnginePreference::Tesseract => {
            woffices_ui::OcrEngineUiPreference::Tesseract
        }
    }
}

pub(super) const fn ocr_engine_from_ui_preference(
    pref: woffices_ui::OcrEngineUiPreference,
) -> crate::config::OcrEnginePreference {
    match pref {
        woffices_ui::OcrEngineUiPreference::Auto => crate::config::OcrEnginePreference::Auto,
        woffices_ui::OcrEngineUiPreference::Windows => crate::config::OcrEnginePreference::Windows,
        woffices_ui::OcrEngineUiPreference::Tesseract => {
            crate::config::OcrEnginePreference::Tesseract
        }
    }
}

pub(super) const fn ui_theme_preference(theme: UiTheme) -> UiThemePreference {
    match theme {
        UiTheme::System => UiThemePreference::System,
        UiTheme::Dark => UiThemePreference::Dark,
        UiTheme::WarmDark => UiThemePreference::WarmDark,
        UiTheme::Light => UiThemePreference::Light,
    }
}

pub(super) const fn ui_theme_from_preference(preference: UiThemePreference) -> UiTheme {
    match preference {
        UiThemePreference::System => UiTheme::System,
        UiThemePreference::Dark => UiTheme::Dark,
        UiThemePreference::WarmDark => UiTheme::WarmDark,
        UiThemePreference::Light => UiTheme::Light,
    }
}

pub(super) const fn ui_font_preference(
    font: crate::config::UiFont,
) -> woffices_ui::UiFontPreference {
    match font {
        crate::config::UiFont::Editorial => woffices_ui::UiFontPreference::Editorial,
        crate::config::UiFont::Modern => woffices_ui::UiFontPreference::Modern,
        crate::config::UiFont::System => woffices_ui::UiFontPreference::System,
    }
}

pub(super) const fn ui_font_from_preference(
    preference: woffices_ui::UiFontPreference,
) -> crate::config::UiFont {
    match preference {
        woffices_ui::UiFontPreference::Editorial => crate::config::UiFont::Editorial,
        woffices_ui::UiFontPreference::Modern => crate::config::UiFont::Modern,
        woffices_ui::UiFontPreference::System => crate::config::UiFont::System,
    }
}

/// Resuelve `(light_mode, warm_dark)` a partir de [`UiTheme`].
pub(super) fn resolve_ui_surface(theme: UiTheme) -> (bool, bool) {
    match theme {
        UiTheme::Light => (true, false),
        UiTheme::WarmDark => (false, true),
        UiTheme::Dark => (false, false),
        UiTheme::System => (crate::platform::system_prefers_light_theme(), false),
    }
}

const fn language_preference(language: Language) -> LanguagePreference {
    match language {
        Language::System => LanguagePreference::System,
        Language::Es => LanguagePreference::Es,
        Language::En => LanguagePreference::En,
    }
}

pub(super) const fn language_from_preference(preference: LanguagePreference) -> Language {
    match preference {
        LanguagePreference::System => Language::System,
        LanguagePreference::Es => Language::Es,
        LanguagePreference::En => Language::En,
    }
}

pub(super) fn resolve_locale(language: Language) -> woffices_ui::Locale {
    match language {
        Language::Es => woffices_ui::Locale::Es,
        Language::En => woffices_ui::Locale::En,
        Language::System => {
            if crate::platform::system_prefers_english() {
                woffices_ui::Locale::En
            } else {
                woffices_ui::Locale::Es
            }
        }
    }
}

const fn density_preference(density: Density) -> DensityPreference {
    match density {
        Density::Comfortable => DensityPreference::Comfortable,
        Density::Compact => DensityPreference::Compact,
    }
}

pub(super) const fn density_from_preference(preference: DensityPreference) -> Density {
    match preference {
        DensityPreference::Comfortable => Density::Comfortable,
        DensityPreference::Compact => Density::Compact,
    }
}

const fn start_view_preference(start_view: StartView) -> StartViewPreference {
    match start_view {
        StartView::Recent => StartViewPreference::Recent,
        StartView::All => StartViewPreference::All,
        StartView::Favorites => StartViewPreference::Favorites,
    }
}

pub(super) const fn start_view_from_preference(preference: StartViewPreference) -> StartView {
    match preference {
        StartViewPreference::Recent => StartView::Recent,
        StartViewPreference::All => StartView::All,
        StartViewPreference::Favorites => StartView::Favorites,
    }
}

pub(super) const fn zoom_mode(preference: ZoomPreference) -> ZoomMode {
    match preference {
        ZoomPreference::FitWidth => ZoomMode::FitWidth,
        ZoomPreference::FitPage => ZoomMode::FitPage,
        ZoomPreference::ActualSize => ZoomMode::Numeric,
    }
}

/// Carpetas habituales del perfil, solo las que existen en este equipo.
///
/// No se inventa un recuento de PDF: la vista de primeros pasos dice que las
/// cifras aparecerán al indexar y el resumen final sale del catálogo real.
pub(super) fn suggested_folders() -> Vec<OnboardingFolder> {
    let Some(profile) = std::env::var_os("USERPROFILE").map(PathBuf::from) else {
        return Vec::new();
    };

    let mut candidates = vec![
        ("Documentos", profile.join("Documents")),
        ("Escritorio", profile.join("Desktop")),
        ("Descargas", profile.join("Downloads")),
    ];
    if let Some(onedrive) = std::env::var_os("OneDrive") {
        candidates.push(("OneDrive", PathBuf::from(onedrive)));
    }

    candidates
        .into_iter()
        .filter(|(_, path)| path.is_dir())
        .map(|(label, path)| OnboardingFolder {
            label: label.to_owned(),
            path: path.display().to_string(),
            selected: false,
        })
        .collect()
}

/// Recuentos de la biblioteca completa en una sola pasada, agrupando primero
/// por grafía exacta con `FxHashMap<&str, usize>` para evitar `to_lowercase()`
/// en cada ocurrencia y conservar la primera grafía encontrada.
pub(super) fn library_counts(records: &[DocumentRecord]) -> LibraryCounts {
    let mut counts = LibraryCounts::default();
    let mut exact_index: FxHashMap<&str, usize> = FxHashMap::default();
    let mut exact_tags: Vec<(&str, usize)> = Vec::new();
    for record in records {
        counts.all += 1;
        if record.favorite {
            counts.favorites += 1;
        }
        if record.scanned {
            counts.scanned += 1;
        }
        if record.last_opened_at.is_some() {
            counts.recent += 1;
        }
        if !record.read {
            counts.unread += 1;
        }
        match record.status {
            DocumentStatus::Failed => counts.failed += 1,
            DocumentStatus::Missing => counts.missing += 1,
            _ => {}
        }
        counts.pages += u64::from(record.page_count);
        counts.size += record.size_bytes;
        for tag in &record.tags {
            let raw = tag.as_str();
            if let Some(&idx) = exact_index.get(raw) {
                exact_tags[idx].1 += 1;
            } else {
                let idx = exact_tags.len();
                exact_index.insert(raw, idx);
                exact_tags.push((raw, 1));
            }
        }
    }
    // Solo las grafías únicas pasan por `to_lowercase()` y el `BTreeMap`,
    // respetando el orden de primera aparición en el catálogo.
    let mut tags: std::collections::BTreeMap<String, (String, usize)> =
        std::collections::BTreeMap::new();
    for (tag, count) in exact_tags {
        let key = tag.to_lowercase();
        tags.entry(key)
            .and_modify(|entry| entry.1 += count)
            .or_insert_with(|| (tag.to_owned(), count));
    }
    counts.tags = tags.into_values().collect();
    counts
}

/// Recuenta `(grupos_duplicados, documentos_duplicados)` sobre registros ya cargados,
/// evitando abrir una lectura adicional en `redb` durante `refresh_library`.
pub(super) fn duplicate_counts(records: &[DocumentRecord]) -> (usize, usize) {
    let mut by_hash: FxHashMap<&str, usize> = FxHashMap::default();
    for record in records {
        if record.status == DocumentStatus::Missing || record.content_hash.trim().is_empty() {
            continue;
        }
        *by_hash.entry(record.content_hash.as_str()).or_insert(0) += 1;
    }
    let mut groups = 0_usize;
    let mut docs = 0_usize;
    for count in by_hash.into_values() {
        if count >= 2 {
            groups += 1;
            docs += count;
        }
    }
    (groups, docs)
}

/// Devuelve los índices de hasta `limit` documentos sugeridos para la vista de búsqueda
/// en `O(N)` mediante selección parcial (`select_nth_unstable_by`).
pub(super) fn top_search_suggestion_indices(docs: &[LibraryDocument], limit: usize) -> Vec<usize> {
    if limit == 0 || docs.is_empty() {
        return Vec::new();
    }
    let mut indices: Vec<usize> = (0..docs.len()).collect();
    let cmp = |&ia: &usize, &ib: &usize| {
        let a = &docs[ia];
        let b = &docs[ib];
        b.favorite
            .cmp(&a.favorite)
            .then_with(|| b.last_opened_at.cmp(&a.last_opened_at))
            .then_with(|| b.added_at.cmp(&a.added_at))
    };
    if indices.len() > limit {
        indices.select_nth_unstable_by(limit - 1, cmp);
        indices.truncate(limit);
    }
    indices.sort_by(cmp);
    indices
}

/// Fabrica el mapa de páginas guardadas a partir de los estados de lectura.
///
/// La página 1 no es una continuación útil, así que no entra en el mapa.
pub(super) fn reading_pages(states: Vec<ReadingStateRecord>) -> FxHashMap<String, u32> {
    states
        .into_iter()
        .filter(|state| state.page > 0)
        .map(|state| (state.document_id, state.page + 1))
        .collect()
}

fn load_search_list(path: &Path) -> Vec<String> {
    let Ok(raw) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let mut items = Vec::new();
    for line in raw.lines().rev() {
        record_search_history(&mut items, line);
    }
    items
}

fn save_search_list(data_dir: &Path, filename: &str, items: &[String]) {
    let path = data_dir.join(filename);
    let tmp = path.with_extension("txt.tmp");
    let content = items.join("\n");
    if std::fs::create_dir_all(data_dir).is_ok() && std::fs::write(&tmp, content).is_ok() {
        if let Err(error) = std::fs::rename(&tmp, &path) {
            let _ = std::fs::remove_file(&tmp);
            eprintln!("No se pudo guardar {filename}: {error}");
        }
    } else {
        let _ = std::fs::remove_file(&tmp);
    }
}

pub(super) fn load_search_history(data_dir: &Path) -> Vec<String> {
    load_search_list(&data_dir.join("search-history.txt"))
}

pub(super) fn save_search_history(data_dir: &Path, history: &[String]) {
    save_search_list(data_dir, "search-history.txt", history);
}

/// Renombra `old` a `new_tag` en `tags`, evitando duplicados sin distinguir mayúsculas.
pub(super) fn rename_tag_in_vec(tags: &mut Vec<String>, old: &str, new_tag: &str) -> bool {
    let has_new_other = tags
        .iter()
        .any(|t| !t.eq_ignore_ascii_case(old) && t.eq_ignore_ascii_case(new_tag));
    let mut changed = false;
    let mut out = Vec::with_capacity(tags.len());
    let mut inserted_new = false;
    for tag in tags.drain(..) {
        if tag.eq_ignore_ascii_case(old) {
            changed |= tag != new_tag || has_new_other;
            if !has_new_other && !inserted_new {
                out.push(new_tag.to_owned());
                inserted_new = true;
            }
        } else {
            out.push(tag);
        }
    }
    *tags = out;
    changed
}

pub(super) fn load_saved_searches(data_dir: &Path) -> Vec<String> {
    load_search_list(&data_dir.join("saved-searches.txt"))
}

pub(super) fn save_saved_searches(data_dir: &Path, saved: &[String]) {
    save_search_list(data_dir, "saved-searches.txt", saved);
}

/// Carga etiquetas creadas desde la barra lateral (sin límite de historial).
pub(super) fn load_custom_tags(data_dir: &Path) -> Vec<String> {
    let Ok(raw) = std::fs::read_to_string(data_dir.join("custom-tags.txt")) else {
        return Vec::new();
    };
    let mut tags: Vec<String> = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || tags.iter().any(|known| known.eq_ignore_ascii_case(trimmed)) {
            continue;
        }
        tags.push(trimmed.to_owned());
    }
    tags
}

/// Guarda de forma atómica las etiquetas creadas desde la barra lateral.
pub(super) fn save_custom_tags(data_dir: &Path, tags: &[String]) {
    save_search_list(data_dir, "custom-tags.txt", tags);
}

/// Incorpora `custom_tags` en `counts_tags` con recuento `0` si ningún PDF las usa aún.
pub(super) fn merge_custom_tags(counts_tags: &mut Vec<(String, usize)>, custom_tags: &[String]) {
    let mut added = false;
    for tag in custom_tags {
        let trimmed = tag.trim();
        if trimmed.is_empty()
            || counts_tags
                .iter()
                .any(|(known, _)| known.eq_ignore_ascii_case(trimmed))
        {
            continue;
        }
        counts_tags.push((trimmed.to_owned(), 0));
        added = true;
    }
    if added {
        counts_tags.sort_by_key(|(name, _)| name.to_lowercase());
    }
}

pub(super) fn to_library_document(
    record: &DocumentRecord,
    reading_page: Option<u32>,
) -> LibraryDocument {
    LibraryDocument {
        id: record.id.clone(),
        title: record.title.clone(),
        author: record.author.clone(),
        path: record.display_path.clone(),
        page_count: record.page_count,
        size_bytes: record.size_bytes,
        status: record.status,
        favorite: record.favorite,
        last_opened_at: record.last_opened_at.clone(),
        added_at: record.added_at.clone(),
        tags: record.tags.clone(),
        reading_page,
        scanned: record.scanned,
        failure: record.failure.clone(),
        read: record.read,
        content_hash: record.content_hash.clone(),
        text_source: record.text_source,
        ocr_engine: record.ocr_engine.clone(),
        ocr_lang: record.ocr_lang.clone(),
        text_chars: record.text_chars,
    }
}

/// Si el documento aún necesita una sonda de metadatos.
///
/// `Stale` se incluye: el archivo existe pero cambió, así que hay que releerlo
/// para volver a `Ready`. `Missing` se reintenta solo con una reconciliación.
pub(super) const fn needs_probe(status: DocumentStatus) -> bool {
    matches!(status, DocumentStatus::Pending | DocumentStatus::Stale)
}

/// Proyección del registro que necesita el planificador de importación.
fn known_document(record: &DocumentRecord) -> KnownDocument {
    KnownDocument {
        id: record.id.clone(),
        path: record.path.clone(),
        content_hash: record.content_hash.clone(),
        size_bytes: record.size_bytes,
        mtime_unix: record.mtime_unix,
    }
}

/// Cruza las raíces configuradas con el catálogo y aplica el resultado.
///
/// Una raíz que no se puede recorrer se omite: una carpeta desconectada no debe
/// marcar como faltantes los documentos de las demás. Si el archivo se movió, la
/// ficha conserva su identificador, sus etiquetas y su progreso: solo cambia la
/// ruta. Los PDF que aparecieron desde la última pasada se indexan y los que
/// cambiaron de contenido quedan pendientes de releer (RF-BIB-06).
///
/// # Errors
///
/// Devuelve [`StoreError`] si no se puede leer o escribir el catálogo.
pub(crate) fn reconcile_into(
    catalog: &CatalogStore,
    roots: &[PathBuf],
    options: &ScanOptions,
) -> Result<ReconcileSummary, StoreError> {
    let records = catalog.list_documents()?;
    let known: Vec<KnownDocument> = records.iter().map(known_document).collect();
    let mut candidates = Vec::new();
    for root in roots {
        if let Ok(mut found) = scan_pdf_files_with_known(root, options, &known) {
            candidates.append(&mut found);
        }
    }

    let plan = plan_reconcile(&candidates, &known);
    // Las altas y los cambios de contenido se resuelven con el mismo plan que
    // una importación; la reconciliación se queda con faltantes, reenlaces y
    // obsoletos. Ambos planes se calculan sobre la misma foto del catálogo.
    let import_plan = plan_import(&candidates, &known);
    let now = crate::clock::now_rfc3339();
    let mut summary = ReconcileSummary::default();
    let mut updates = Vec::new();

    for action in plan.actions {
        match action {
            ReconcileAction::Missing { document_id } => {
                if let Some(mut record) = catalog.get_document(&document_id)?
                    && record.status != DocumentStatus::Missing
                {
                    record.status = DocumentStatus::Missing;
                    record.failure = Some(messages::FILE_NOT_IN_PATH.to_owned());
                    record.updated_at = now.clone();
                    updates.push(record);
                    summary.missing += 1;
                }
            }
            ReconcileAction::Moved {
                document_id,
                candidate,
            } => {
                if let Some(mut record) = catalog.get_document(&document_id)? {
                    record.path = canonical_path(&candidate.path);
                    record.display_path.clone_from(&record.path);
                    record.size_bytes = candidate.size_bytes;
                    record.mtime_unix = candidate.mtime_unix;
                    // El hash no cambió: lo que ya estaba listo sigue listo.
                    if matches!(
                        record.status,
                        DocumentStatus::Missing | DocumentStatus::Stale
                    ) {
                        record.status = DocumentStatus::Ready;
                    }
                    record.failure = None;
                    record.updated_at = now.clone();
                    updates.push(record);
                    summary.moved += 1;
                }
            }
            ReconcileAction::Stale { document_id } => {
                if let Some(mut record) = catalog.get_document(&document_id)?
                    && record.status != DocumentStatus::Stale
                {
                    record.status = DocumentStatus::Stale;
                    record.text_source = woffices_core::TextSource::Native;
                    record.ocr_engine = None;
                    record.ocr_lang = None;
                    record.text_chars = 0;
                    record.scanned = false;
                    record.updated_at = now.clone();
                    summary.changed_ids.push(record.id.clone());
                    updates.push(record);
                    summary.stale += 1;
                }
            }
        }
    }
    catalog.upsert_documents_batch(&updates)?;

    // Después de reenlazar, una importación normal añade los PDF nuevos y
    // refresca los que cambiaron de contenido.
    let imported = apply_import_plan(catalog, import_plan, &now)?;
    summary.added = imported.added;
    summary.updated = imported.updated;
    summary.added_paths = imported.added_paths;
    summary.changed_ids.extend(imported.changed_ids);

    Ok(summary)
}

/// Escribe en el catálogo el resultado de un plan de importación.
pub(super) fn apply_import_plan(
    catalog: &CatalogStore,
    actions: Vec<ImportAction>,
    now: &str,
) -> Result<ImportSummary, StoreError> {
    let mut summary = ImportSummary::default();
    let mut batch = Vec::new();

    for action in actions {
        match action {
            ImportAction::New(candidate) => {
                let id = document_id_for_hash(&candidate.content_hash);
                let canon = PathBuf::from(canonical_path(&candidate.path));
                if summary.added_paths.len() < 20 {
                    summary.added_paths.push(canon.clone());
                }
                let record = DocumentRecord::new_pending(
                    DocumentId::new(id),
                    canon,
                    candidate.content_hash,
                    candidate.size_bytes,
                    candidate.mtime_unix,
                    now.to_owned(),
                );
                batch.push(record);
                summary.added += 1;
            }
            ImportAction::Changed {
                candidate,
                document_id,
            } => {
                if let Some(mut record) = catalog.get_document(&document_id)? {
                    record.path = canonical_path(&candidate.path);
                    record.display_path = record.path.clone();
                    record.content_hash = candidate.content_hash;
                    record.size_bytes = candidate.size_bytes;
                    record.mtime_unix = candidate.mtime_unix;
                    record.status = DocumentStatus::Pending;
                    record.pages_done = 0;
                    record.failure = None;
                    record.text_source = woffices_core::TextSource::Native;
                    record.ocr_engine = None;
                    record.ocr_lang = None;
                    record.text_chars = 0;
                    record.scanned = false;
                    record.updated_at = now.to_owned();
                    summary.changed_ids.push(record.id.clone());
                    batch.push(record);
                    summary.updated += 1;
                }
            }
            ImportAction::Duplicate { .. } => summary.duplicates += 1,
            ImportAction::Unchanged { .. } => summary.unchanged += 1,
        }
    }
    catalog.upsert_documents_batch(&batch)?;

    Ok(summary)
}

/// Escanea `folder`, decide qué hacer y escribe el resultado en el catálogo.
pub(crate) fn import_into(
    catalog: &CatalogStore,
    folder: &Path,
) -> Result<ImportSummary, LibraryTaskError> {
    let existing = catalog.list_documents()?;
    let known: Vec<KnownDocument> = existing.iter().map(known_document).collect();
    let candidates = scan_pdf_files_with_known(folder, &ScanOptions::default(), &known)?;

    let actions = plan_import(&candidates, &known);
    let now = crate::clock::now_rfc3339();
    Ok(apply_import_plan(catalog, actions, &now)?)
}

/// `true` si la consulta incluye algún filtro de catálogo que se aplica sobre registros.
pub(super) fn has_catalog_filters(parsed: &ParsedQuery) -> bool {
    !parsed.tags.is_empty()
        || !parsed.is_filters.is_empty()
        || parsed.after.is_some()
        || parsed.before.is_some()
        || !parsed.paths.is_empty()
}

/// Evalúa los filtros estructurados (`tag:`, `is:`, `after:`, `before:`, `path:`).
pub(super) fn matches_parsed_filters(record: &DocumentRecord, parsed: &ParsedQuery) -> bool {
    for tag in &parsed.tags {
        if !record
            .tags
            .iter()
            .any(|known| known.eq_ignore_ascii_case(tag))
        {
            return false;
        }
    }
    for flag in &parsed.is_filters {
        let ok = match flag {
            IsFilter::Favorite => record.favorite,
            IsFilter::Read => record.read,
            IsFilter::Unread => !record.read,
            IsFilter::Missing => record.status == DocumentStatus::Missing,
            IsFilter::Failed => record.status == DocumentStatus::Failed,
            IsFilter::Scanned => record.scanned,
        };
        if !ok {
            return false;
        }
    }
    let added_date = record.added_at.get(..10).unwrap_or("");
    if let Some(after) = parsed.after.as_deref()
        && (added_date.is_empty() || added_date < after)
    {
        return false;
    }
    if let Some(before) = parsed.before.as_deref()
        && (added_date.is_empty() || added_date > before)
    {
        return false;
    }
    if !parsed.paths.is_empty() {
        let path_lower = record.display_path.to_lowercase();
        if !parsed
            .paths
            .iter()
            .all(|sub| path_lower.contains(&sub.to_lowercase()))
        {
            return false;
        }
    }
    true
}

/// Nombre sugerido para el archivo de respaldo portable (`RF-SIS-03`).
pub(super) fn backup_default_filename(now_rfc3339: &str) -> String {
    match now_rfc3339.get(..10) {
        Some(day) => format!("woffices-respaldo-{day}.json"),
        None => "woffices-respaldo.json".to_owned(),
    }
}

/// Indica si el lector alcanzó la última página de un documento de varias páginas (`RF-ORG-05`).
pub(super) const fn reached_last_page(
    current_page: usize,
    total_pages: usize,
    two_page: bool,
) -> bool {
    if total_pages <= 1 {
        return false;
    }
    let rightmost = if two_page {
        current_page.saturating_add(1)
    } else {
        current_page
    };
    rightmost.saturating_add(1) >= total_pages
}

/// Convierte una selección en rectángulos por línea usando `selection_boxes`
/// (rango inclusivo `from..=to`), coincidiendo con el sombreado en pantalla.
pub(super) fn selection_rects_for_pages(
    selection: TextSelection,
    page_texts: &FxHashMap<usize, PageText>,
) -> Vec<(usize, PdfRect)> {
    let (start, end) = selection.ordered();
    let mut result = Vec::new();
    for page in start.page..=end.page {
        let Some(text) = page_texts.get(&page) else {
            continue;
        };
        let Some((from, to)) = selection.range_in(page, text.chars.len()) else {
            continue;
        };
        for (x, y, width, height) in text.selection_boxes(from, to) {
            result.push((page, PdfRect::new(x, y, width, height)));
        }
    }
    result
}

/// Nombre sugerido para exportar una página como imagen PNG (`RF-LEC-07`).
pub(super) fn page_export_filename(path: Option<&Path>, page: usize) -> String {
    let stem = path
        .and_then(Path::file_stem)
        .and_then(std::ffi::OsStr::to_str)
        .filter(|name| !name.trim().is_empty())
        .unwrap_or("documento");
    format!("{stem} - p{}.png", page + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_tags_round_trip_without_history_cap_and_merge_zero_counts() {
        let dir = std::env::temp_dir().join(format!("woffices-tags-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let tags: Vec<String> = (0..25).map(|i| format!("Tag{i:02}")).collect();
        let mut with_dup = tags.clone();
        with_dup.push("tag00".to_owned());
        with_dup.push("   ".to_owned());

        save_custom_tags(&dir, &with_dup);
        let loaded = load_custom_tags(&dir);
        let _ = std::fs::remove_dir_all(&dir);

        assert_eq!(loaded, tags);

        let mut counts_tags = vec![("tag00".to_owned(), 3), ("Zebra".to_owned(), 1)];
        merge_custom_tags(&mut counts_tags, &["Tag00".to_owned(), "Alpha".to_owned()]);
        assert_eq!(
            counts_tags,
            vec![
                ("Alpha".to_owned(), 0),
                ("tag00".to_owned(), 3),
                ("Zebra".to_owned(), 1),
            ]
        );
    }

    #[test]
    fn duplicate_counts_matches_catalog_rules_without_missing_or_empty() {
        let make = |id: &str, hash: &str, status: DocumentStatus| {
            let mut rec = DocumentRecord::new_pending(
                DocumentId::new(id),
                PathBuf::from(format!(r"C:\docs\{id}.pdf")),
                hash.to_owned(),
                100,
                0,
                "2026-01-01T00:00:00Z".to_owned(),
            );
            rec.status = status;
            rec
        };
        let records = [
            make("1", "aaa", DocumentStatus::Ready),
            make("2", "aaa", DocumentStatus::Ready),
            make("3", "aaa", DocumentStatus::Missing),
            make("4", "bbb", DocumentStatus::Ready),
            make("5", "   ", DocumentStatus::Ready),
            make("6", "", DocumentStatus::Ready),
            make("7", "ccc", DocumentStatus::Ready),
            make("8", "ccc", DocumentStatus::Failed),
            make("9", "ccc", DocumentStatus::Ready),
        ];
        assert_eq!(duplicate_counts(&records), (2, 5));
    }

    #[test]
    fn top_search_suggestion_indices_orders_favorites_and_recents() {
        let make =
            |id: &str, favorite: bool, last_opened: Option<&str>, added: &str| LibraryDocument {
                id: id.to_owned(),
                title: id.to_owned(),
                author: None,
                path: format!(r"C:\docs\{id}.pdf"),
                page_count: 1,
                size_bytes: 1,
                status: DocumentStatus::Ready,
                favorite,
                last_opened_at: last_opened.map(str::to_owned),
                added_at: added.to_owned(),
                tags: Vec::new(),
                reading_page: None,
                scanned: false,
                failure: None,
                read: false,
                content_hash: id.to_owned(),
                text_source: woffices_core::TextSource::Native,
                ocr_engine: None,
                ocr_lang: None,
                text_chars: 0,
            };
        let docs = [
            make("old", false, None, "2026-01-01T00:00:00Z"),
            make(
                "recent",
                false,
                Some("2026-02-01T00:00:00Z"),
                "2026-01-02T00:00:00Z",
            ),
            make("fav_old", true, None, "2026-01-03T00:00:00Z"),
            make(
                "fav_new",
                true,
                Some("2026-03-01T00:00:00Z"),
                "2026-01-04T00:00:00Z",
            ),
            make("newer", false, None, "2026-04-01T00:00:00Z"),
        ];
        let picked = top_search_suggestion_indices(&docs, 4);
        let ids: Vec<&str> = picked.iter().map(|&i| docs[i].id.as_str()).collect();
        assert_eq!(ids, vec!["fav_new", "fav_old", "recent", "newer"]);
    }

    #[test]
    fn duplicate_counts_matches_catalog_find_duplicate_groups_on_10k_docs() {
        let dir = std::env::temp_dir().join(format!(
            "woffices_dup_parity_10k_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        ));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        let catalog = CatalogStore::open(dir.join("catalog.redb")).expect("open catalog");

        let mut records = Vec::with_capacity(10_000);
        for i in 0..10_000_usize {
            let hash = if i % 50 == 0 {
                String::new()
            } else if i % 50 == 1 {
                "   ".to_owned()
            } else if i % 7 == 0 {
                format!("dup-{:04}", i % 210)
            } else {
                format!("uniq-{i:06}")
            };
            let mut rec = DocumentRecord::new_pending(
                DocumentId::new(format!("doc-{i:05}")),
                PathBuf::from(format!(r"C:\docs\doc-{i:05}.pdf")),
                hash,
                100 + i as u64,
                0,
                "2026-01-01T00:00:00Z".to_owned(),
            );
            rec.status = match i % 20 {
                0 => DocumentStatus::Missing,
                1 => DocumentStatus::Failed,
                2 => DocumentStatus::Pending,
                _ => DocumentStatus::Ready,
            };
            records.push(rec);
        }
        catalog
            .upsert_documents_batch(&records)
            .expect("upsert 10k docs");

        let groups = catalog
            .find_duplicate_groups()
            .expect("find duplicate groups");
        let expected_groups = groups.len();
        let expected_docs: usize = groups.iter().map(|g| g.documents.len()).sum();

        assert_eq!(duplicate_counts(&records), (expected_groups, expected_docs));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn top_search_suggestion_indices_matches_full_sort_on_10k_docs() {
        let docs: Vec<LibraryDocument> = (0..10_000_usize)
            .map(|i| LibraryDocument {
                id: format!("doc-{i:05}"),
                title: format!("Doc {i}"),
                author: None,
                path: format!(r"C:\docs\doc-{i:05}.pdf"),
                page_count: 1,
                size_bytes: 1,
                status: DocumentStatus::Ready,
                favorite: i % 13 == 0,
                last_opened_at: (i % 5 == 0)
                    .then(|| format!("2026-01-{:02}T00:00:00Z", (i % 28) + 1)),
                added_at: format!("2025-{:02}-{:02}T00:00:00Z", (i % 12) + 1, (i % 28) + 1),
                tags: Vec::new(),
                reading_page: None,
                scanned: false,
                failure: None,
                read: false,
                content_hash: format!("h-{i:05}"),
                text_source: woffices_core::TextSource::Native,
                ocr_engine: None,
                ocr_lang: None,
                text_chars: 0,
            })
            .collect();

        let fast = top_search_suggestion_indices(&docs, 4);
        let mut expected: Vec<usize> = (0..docs.len()).collect();
        expected.sort_by(|&a, &b| {
            docs[b]
                .favorite
                .cmp(&docs[a].favorite)
                .then_with(|| docs[b].last_opened_at.cmp(&docs[a].last_opened_at))
                .then_with(|| docs[b].added_at.cmp(&docs[a].added_at))
        });
        expected.truncate(4);

        let fast_keys: Vec<_> = fast
            .iter()
            .map(|&i| {
                (
                    &docs[i].favorite,
                    &docs[i].last_opened_at,
                    &docs[i].added_at,
                )
            })
            .collect();
        let expected_keys: Vec<_> = expected
            .iter()
            .map(|&i| {
                (
                    &docs[i].favorite,
                    &docs[i].last_opened_at,
                    &docs[i].added_at,
                )
            })
            .collect();
        assert_eq!(fast_keys, expected_keys);
    }

    #[test]
    fn library_counts_exact_dedup_matches_and_outperforms_lowercase_on_10k_docs() {
        let palette = [
            "Auditoría",
            "auditoría",
            "Rust",
            "rust",
            "Finanzas",
            "Sistemas",
            "Normativa",
            "Español",
            "Lectura",
            "Examen",
        ];
        let records: Vec<DocumentRecord> = (0..10_000_usize)
            .map(|i| {
                let mut rec = DocumentRecord::new_pending(
                    DocumentId::new(format!("doc-{i:05}")),
                    PathBuf::from(format!(r"C:\docs\doc-{i:05}.pdf")),
                    format!("h-{i:05}"),
                    1024,
                    0,
                    "2026-01-01T00:00:00Z".to_owned(),
                );
                rec.status = DocumentStatus::Ready;
                rec.tags = (0..5)
                    .map(|k| palette[(i + k * 3) % palette.len()].to_owned())
                    .collect();
                rec
            })
            .collect();

        let legacy_counts = |recs: &[DocumentRecord]| {
            let mut counts = LibraryCounts::default();
            let mut tags: std::collections::BTreeMap<String, (String, usize)> =
                std::collections::BTreeMap::new();
            for rec in recs {
                counts.all += 1;
                if rec.favorite {
                    counts.favorites += 1;
                }
                if rec.scanned {
                    counts.scanned += 1;
                }
                if rec.last_opened_at.is_some() {
                    counts.recent += 1;
                }
                if !rec.read {
                    counts.unread += 1;
                }
                match rec.status {
                    DocumentStatus::Failed => counts.failed += 1,
                    DocumentStatus::Missing => counts.missing += 1,
                    _ => {}
                }
                counts.pages += u64::from(rec.page_count);
                counts.size += rec.size_bytes;
                for tag in &rec.tags {
                    let key = tag.to_lowercase();
                    tags.entry(key)
                        .and_modify(|entry| entry.1 += 1)
                        .or_insert_with(|| (tag.clone(), 1));
                }
            }
            counts.tags = tags.into_values().collect();
            counts
        };

        let expected = legacy_counts(&records).tags;
        let actual = library_counts(&records).tags;
        assert_eq!(actual, expected);

        let t_legacy = std::time::Instant::now();
        let mut legacy_sum = 0_usize;
        for _ in 0..10 {
            legacy_sum += std::hint::black_box(legacy_counts(&records).tags).len();
        }
        let legacy_us = t_legacy.elapsed().as_micros();

        let t_fast = std::time::Instant::now();
        let mut fast_sum = 0_usize;
        for _ in 0..10 {
            fast_sum += std::hint::black_box(library_counts(&records).tags).len();
        }
        let fast_us = t_fast.elapsed().as_micros();

        assert_eq!(fast_sum, legacy_sum);
        println!(
            "[perf] library_counts (10k docs × 5 tags × 10 passes): legacy={} µs, exact_dedup={} µs (speedup {:.2}x)",
            legacy_us,
            fast_us,
            legacy_us as f64 / fast_us.max(1) as f64
        );
        assert!(
            fast_us * 3 < legacy_us * 2,
            "se esperaba >=1.5x mejora: legacy={legacy_us} µs, exact_dedup={fast_us} µs"
        );
    }
}
