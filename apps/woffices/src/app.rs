use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use eframe::egui::{self, Vec2};
use woffices_core::{DocumentId, DocumentMetadata, DocumentStatus, ReaderTheme, RenderQuality};
use woffices_import::{
    ImportAction, KnownDocument, ScanOptions, canonical_path, document_id_for_hash, plan_import,
    scan_pdf_files,
};
use woffices_pdf::{PdfEngine, RenderRequest, RenderResponse, spawn_render_worker};
use woffices_store::{CatalogStore, DocumentRecord};
use woffices_ui::reader::{
    CanvasOutput, PAGE_GAP, PAGE_INPUT_ID, PageView, ToolbarAction, render_canvas,
    render_empty_state, render_outline, render_toolbar,
};
use woffices_ui::{
    LibraryAction, LibraryDocument, LibraryView, Theme, reader_theme_label, render_library,
};

const MAX_CACHED_PAGES: usize = 24;
/// Espera antes de sustituir la pasada rápida por la nítida.
const SHARP_DELAY: Duration = Duration::from_millis(160);

/// Empaqueta `(primera, última)` página visible en un `AtomicI64`.
fn pack_range(first: usize, last: usize) -> i64 {
    ((first as i64) << 32) | (last as i64 & 0xffff_ffff)
}

/// Vista activa de la aplicación.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Screen {
    Library,
    Reader,
}

pub struct WofficesApp {
    requests: Sender<RenderRequest>,
    responses: Receiver<RenderResponse>,
    /// Espejos de los átomos compartidos con el hilo de render.
    current_generation: Arc<AtomicU64>,
    visible_range: Arc<AtomicI64>,
    init_error: Option<String>,
    error_message: Option<String>,
    current_path: Option<PathBuf>,
    current_page: usize,
    total_pages: usize,
    page_sizes: Vec<Vec2>,
    zoom: f32,
    page_theme: ReaderTheme,
    sidebar_open: bool,
    page_views: HashMap<usize, PageView>,
    /// Calidad pendiente por página (solo una a la vez para evitar carreras).
    pending: HashMap<usize, RenderQuality>,
    page_input: String,
    generation: u64,
    is_loading: bool,
    scroll_offset: f32,
    prev_scroll_offset: f32,
    viewport_height: f32,
    viewport_width: f32,
    desired_scroll_offset: Option<f32>,
    last_interaction: Instant,
    screen: Screen,
    catalog: Option<Arc<CatalogStore>>,
    catalog_error: Option<String>,
    records: Vec<DocumentRecord>,
    library_view: LibraryView,
    import_status: Option<String>,
    import_sender: Sender<ImportEvent>,
    import_receiver: Receiver<ImportEvent>,
    importing: bool,
    current_document_id: Option<String>,
    /// Documentos con una sonda de metadatos en vuelo; evita peticiones dobles.
    probing: HashSet<String>,
}

impl Default for WofficesApp {
    fn default() -> Self {
        let (requests, request_receiver) = channel();
        let (response_sender, responses) = channel();

        let current_generation = Arc::new(AtomicU64::new(0));
        let visible_range = Arc::new(AtomicI64::new(0));

        let mut init_error = None;
        let engine = match PdfEngine::init() {
            Ok(engine) => Some(engine),
            Err(error) => {
                init_error = Some(error.to_string());
                None
            }
        };
        if let Err(error) = spawn_render_worker(
            engine,
            request_receiver,
            response_sender,
            Arc::clone(&current_generation),
            Arc::clone(&visible_range),
        ) && init_error.is_none()
        {
            init_error = Some(error.to_string());
        }

        let (catalog, catalog_error, records) = open_catalog();
        let (import_sender, import_receiver) = channel();

        Self {
            requests,
            responses,
            current_generation,
            visible_range,
            init_error,
            error_message: None,
            current_path: None,
            current_page: 0,
            total_pages: 0,
            page_sizes: Vec::new(),
            zoom: 1.0,
            page_theme: ReaderTheme::DarkSoft,
            sidebar_open: false,
            page_views: HashMap::new(),
            pending: HashMap::new(),
            page_input: "1".to_string(),
            generation: 0,
            is_loading: false,
            scroll_offset: 0.0,
            prev_scroll_offset: 0.0,
            viewport_height: 700.0,
            viewport_width: 1000.0,
            desired_scroll_offset: None,
            last_interaction: Instant::now(),
            screen: Screen::Library,
            catalog,
            catalog_error,
            records,
            library_view: LibraryView::default(),
            import_status: None,
            import_sender,
            import_receiver,
            importing: false,
            current_document_id: None,
            probing: HashSet::new(),
        }
    }
}

/// Evento que el hilo de importación envía a la UI.
enum ImportEvent {
    Finished(Result<ImportSummary, String>),
}

/// Resumen de una pasada de importación para la barra de estado.
#[derive(Default)]
struct ImportSummary {
    added: usize,
    updated: usize,
    duplicates: usize,
    unchanged: usize,
}

impl ImportSummary {
    fn message(&self) -> String {
        let mut parts = Vec::new();
        if self.added > 0 {
            parts.push(format!("{} nuevos", self.added));
        }
        if self.updated > 0 {
            parts.push(format!("{} actualizados", self.updated));
        }
        if self.duplicates > 0 {
            parts.push(format!("{} duplicados", self.duplicates));
        }
        if self.unchanged > 0 {
            parts.push(format!("{} sin cambios", self.unchanged));
        }
        if parts.is_empty() {
            "No se encontraron PDFs en la carpeta.".to_owned()
        } else {
            format!("Importación completada: {}.", parts.join(", "))
        }
    }
}

/// Ruta del catálogo dentro de `%LOCALAPPDATA%\Woffices\Docs`.
fn catalog_path() -> Result<PathBuf, String> {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let dir = base.join("Woffices").join("Docs");
    std::fs::create_dir_all(&dir)
        .map_err(|error| format!("No se pudo preparar el directorio de datos: {error}"))?;
    Ok(dir.join("catalog.redb"))
}

fn open_catalog() -> (
    Option<Arc<CatalogStore>>,
    Option<String>,
    Vec<DocumentRecord>,
) {
    let path = match catalog_path() {
        Ok(path) => path,
        Err(error) => return (None, Some(error), Vec::new()),
    };

    let store = match CatalogStore::open(&path) {
        Ok(store) => store,
        Err(error) => return (None, Some(error.to_string()), Vec::new()),
    };

    match store.list_documents() {
        Ok(mut records) => {
            sort_records(&mut records);
            (Some(Arc::new(store)), None, records)
        }
        Err(error) => (Some(Arc::new(store)), Some(error.to_string()), Vec::new()),
    }
}

/// Orden estable de la biblioteca: lo actualizado primero y, a igualdad, título.
fn sort_records(records: &mut [DocumentRecord]) {
    records.sort_by(|a, b| {
        b.updated_at
            .cmp(&a.updated_at)
            .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
    });
}

fn to_library_document(record: &DocumentRecord) -> LibraryDocument {
    LibraryDocument {
        id: record.id.clone(),
        title: record.title.clone(),
        author: record.author.clone(),
        path: record.display_path.clone(),
        page_count: record.page_count,
        size_bytes: record.size_bytes,
        status: DocumentStatus::parse(&record.status).unwrap_or(DocumentStatus::Failed),
        favorite: record.favorite,
        last_opened_at: record.last_opened_at.clone(),
    }
}

/// Escanea `folder`, decide qué hacer y escribe el resultado en el catálogo.
fn import_into(catalog: &CatalogStore, folder: &Path) -> Result<ImportSummary, String> {
    let candidates =
        scan_pdf_files(folder, &ScanOptions::default()).map_err(|error| error.to_string())?;
    let existing = catalog
        .list_documents()
        .map_err(|error| error.to_string())?;
    let known: Vec<KnownDocument> = existing
        .iter()
        .map(|record| KnownDocument {
            id: record.id.clone(),
            path: record.path.clone(),
            content_hash: record.content_hash.clone(),
            size_bytes: record.size_bytes,
            mtime_unix: record.mtime_unix,
        })
        .collect();

    let actions = plan_import(&candidates, &known);
    let now = crate::clock::now_rfc3339();
    let mut summary = ImportSummary::default();

    for action in actions {
        match action {
            ImportAction::New(candidate) => {
                let id = document_id_for_hash(&candidate.content_hash);
                let record = DocumentRecord::new_pending(
                    DocumentId::new(id),
                    PathBuf::from(canonical_path(&candidate.path)),
                    candidate.content_hash,
                    candidate.size_bytes,
                    candidate.mtime_unix,
                    now.clone(),
                );
                catalog
                    .upsert_document(&record)
                    .map_err(|error| error.to_string())?;
                summary.added += 1;
            }
            ImportAction::Changed {
                candidate,
                document_id,
            } => {
                if let Some(mut record) = catalog
                    .get_document(&document_id)
                    .map_err(|error| error.to_string())?
                {
                    record.path = canonical_path(&candidate.path);
                    record.display_path = record.path.clone();
                    record.content_hash = candidate.content_hash;
                    record.size_bytes = candidate.size_bytes;
                    record.mtime_unix = candidate.mtime_unix;
                    record.status = DocumentStatus::Pending.as_str().to_owned();
                    record.pages_done = 0;
                    record.failure = None;
                    record.updated_at = now.clone();
                    catalog
                        .upsert_document(&record)
                        .map_err(|error| error.to_string())?;
                    summary.updated += 1;
                }
            }
            ImportAction::Duplicate { .. } => summary.duplicates += 1,
            ImportAction::Unchanged { .. } => summary.unchanged += 1,
        }
    }

    Ok(summary)
}

impl WofficesApp {
    fn bump_generation(&mut self) {
        self.generation += 1;
        self.current_generation
            .store(self.generation, Ordering::Relaxed);
        self.mark_interacted();
    }

    fn mark_interacted(&mut self) {
        self.last_interaction = Instant::now();
    }

    pub fn open_file<P: AsRef<Path>>(&mut self, path: P) {
        self.screen = Screen::Reader;
        self.bump_generation();
        self.page_views.clear();
        self.pending.clear();
        self.visible_range
            .store(pack_range(0, 0), Ordering::Relaxed);
        self.total_pages = 0;
        self.page_sizes.clear();
        self.current_page = 0;
        self.page_input = "1".to_string();
        self.scroll_offset = 0.0;
        self.prev_scroll_offset = 0.0;
        self.desired_scroll_offset = Some(0.0);
        self.is_loading = true;
        self.error_message = None;
        self.current_path = Some(path.as_ref().to_path_buf());
        self.current_document_id = self
            .records
            .iter()
            .find(|record| record.path == canonical_path(path.as_ref()))
            .map(|record| record.id.clone());

        let _ = self.requests.send(RenderRequest::Open {
            path: path.as_ref().to_path_buf(),
            generation: self.generation,
        });
    }

    pub fn open_file_dialog(&mut self) {
        let file = rfd::FileDialog::new()
            .add_filter("Documento PDF (*.pdf)", &["pdf"])
            .set_title("Seleccionar documento PDF")
            .pick_file();

        if let Some(path) = file {
            self.open_file(path);
        }
    }

    fn refresh_library(&mut self) {
        let Some(catalog) = self.catalog.as_ref() else {
            return;
        };
        match catalog.list_documents() {
            Ok(mut records) => {
                sort_records(&mut records);
                self.records = records;
                self.catalog_error = None;
            }
            Err(error) => self.catalog_error = Some(error.to_string()),
        }
    }

    fn library_documents(&self) -> Vec<LibraryDocument> {
        self.records.iter().map(to_library_document).collect()
    }

    fn open_document_by_id(&mut self, id: &str) {
        let path = {
            let Some(record) = self.records.iter().find(|record| record.id == id) else {
                return;
            };
            PathBuf::from(&record.path)
        };
        self.open_file(path);
        self.touch_opened(id);
    }

    fn touch_opened(&mut self, id: &str) {
        let now = crate::clock::now_rfc3339();
        {
            let Some(catalog) = self.catalog.as_ref() else {
                return;
            };
            if let Ok(Some(mut record)) = catalog.get_document(id) {
                record.last_opened_at = Some(now.clone());
                record.updated_at = now;
                let _ = catalog.upsert_document(&record);
            }
        }
        self.refresh_library();
    }

    /// Refleja en el catálogo que el documento abierto tiene `total_pages`.
    fn note_opened(&mut self, total_pages: u32) {
        let Some(id) = self.current_document_id.clone() else {
            return;
        };
        let now = crate::clock::now_rfc3339();
        {
            let Some(catalog) = self.catalog.as_ref() else {
                return;
            };
            if let Ok(Some(mut record)) = catalog.get_document(&id) {
                record.page_count = total_pages;
                record.pages_done = total_pages;
                record.status = DocumentStatus::Ready.as_str().to_owned();
                record.failure = None;
                record.last_opened_at = Some(now.clone());
                record.updated_at = now;
                let _ = catalog.upsert_document(&record);
            }
        }
        self.refresh_library();
    }

    fn import_folder(&mut self) {
        if self.importing {
            return;
        }

        let Some(folder) = rfd::FileDialog::new()
            .set_title("Importar carpeta con PDFs")
            .pick_folder()
        else {
            return;
        };

        let Some(catalog) = self.catalog.as_ref().map(Arc::clone) else {
            self.import_status = Some("El catálogo no está disponible.".to_owned());
            return;
        };

        let sender = self.import_sender.clone();
        let spawned = std::thread::Builder::new()
            .name("woffices-import".to_string())
            .spawn(move || {
                let outcome = import_into(&catalog, &folder);
                let _ = sender.send(ImportEvent::Finished(outcome));
            });

        match spawned {
            Ok(_handle) => {
                self.importing = true;
                self.import_status = Some("Importando carpeta…".to_owned());
            }
            Err(error) => {
                self.import_status = Some(format!("No se pudo iniciar la importación: {error}"));
            }
        }
    }

    /// Recoge el resultado de la importación en segundo plano.
    fn drain_import_events(&mut self) {
        loop {
            match self.import_receiver.try_recv() {
                Ok(ImportEvent::Finished(Ok(summary))) => {
                    self.importing = false;
                    self.import_status = Some(summary.message());
                    self.refresh_library();
                    self.probe_unresolved();
                }
                Ok(ImportEvent::Finished(Err(error))) => {
                    self.importing = false;
                    self.import_status = Some(error);
                    self.refresh_library();
                }
                Err(std::sync::mpsc::TryRecvError::Empty)
                | Err(std::sync::mpsc::TryRecvError::Disconnected) => break,
            }
        }
    }

    /// Encola una sonda de metadatos por cada documento aún pendiente.
    ///
    /// La sonda corre en el hilo de PDFium, así que la UI nunca toca FFI.
    fn probe_unresolved(&mut self) {
        let mut pending = Vec::new();
        for record in &self.records {
            if self.probing.contains(&record.id) {
                continue;
            }
            let status = DocumentStatus::parse(&record.status).unwrap_or(DocumentStatus::Failed);
            if status == DocumentStatus::Pending {
                pending.push((record.id.clone(), PathBuf::from(&record.path)));
            }
        }

        for (document_id, path) in pending {
            if self
                .requests
                .send(RenderRequest::Probe {
                    document_id: document_id.clone(),
                    path,
                })
                .is_ok()
            {
                self.probing.insert(document_id);
            }
        }
    }

    fn apply_metadata(&self, document_id: &str, metadata: &DocumentMetadata) {
        let Some(catalog) = self.catalog.as_ref() else {
            return;
        };
        let Ok(Some(mut record)) = catalog.get_document(document_id) else {
            return;
        };

        record.page_count = metadata.page_count;
        record.pages_done = metadata.page_count;
        if let Some(title) = metadata.title.as_ref() {
            record.title.clone_from(title);
        }
        if let Some(author) = metadata.author.as_ref() {
            record.author = Some(author.clone());
        }
        record.status = DocumentStatus::Ready.as_str().to_owned();
        record.failure = None;
        record.updated_at = crate::clock::now_rfc3339();
        let _ = catalog.upsert_document(&record);
    }

    fn mark_probe_failed(&self, document_id: &str, message: &str) {
        let Some(catalog) = self.catalog.as_ref() else {
            return;
        };
        let Ok(Some(mut record)) = catalog.get_document(document_id) else {
            return;
        };

        record.status = DocumentStatus::Failed.as_str().to_owned();
        record.failure = Some(message.to_owned());
        record.updated_at = crate::clock::now_rfc3339();
        let _ = catalog.upsert_document(&record);
    }

    fn handle_library_shortcuts(&mut self, ctx: &egui::Context) {
        let mut import = false;
        ctx.input(|input| {
            if input.modifiers.ctrl && input.key_pressed(egui::Key::O) {
                import = true;
            }
        });
        if import {
            self.import_folder();
        }
    }

    /// Las texturas siguen en pantalla como marcador de posición, pero se
    /// marcan como obsoletas para que se vuelvan a renderizar progresivamente.
    fn invalidate_render_cache(&mut self) {
        self.bump_generation();
        self.pending.clear();
        for view in self.page_views.values_mut() {
            view.generation = 0;
        }
    }

    fn set_zoom(&mut self, next_zoom: f32) {
        let next_zoom = next_zoom.clamp(0.25, 4.0);
        if (next_zoom - self.zoom).abs() < 0.001 {
            return;
        }

        // Ancla el zoom en el punto visible de la página actual.
        if !self.page_sizes.is_empty() && self.current_page < self.total_pages {
            let anchor = self.current_page;
            let height_before = self.page_sizes[anchor].y * self.zoom;
            let fraction = if height_before > 0.0 {
                ((self.scroll_offset - self.page_top(anchor, self.zoom)) / height_before)
                    .clamp(0.0, 1.0)
            } else {
                0.0
            };
            let top_after = self.page_top(anchor, next_zoom);
            self.desired_scroll_offset =
                Some(top_after + fraction * self.page_sizes[anchor].y * next_zoom);
        }

        self.zoom = next_zoom;
        // Actualizamos el tamaño lógico ya para que el layout no salte; la
        // textura antigua se estira unos milisegundos hasta la pasada rápida.
        for (&page, view) in &mut self.page_views {
            if let Some(size) = self.page_sizes.get(page) {
                view.display_size = *size * next_zoom;
            }
        }
        self.invalidate_render_cache();
    }

    fn page_top(&self, page: usize, zoom: f32) -> f32 {
        self.page_sizes
            .iter()
            .take(page)
            .map(|size| size.y * zoom + PAGE_GAP)
            .sum()
    }

    fn goto_page(&mut self, page: usize) {
        if page >= self.total_pages {
            return;
        }
        self.current_page = page;
        self.page_input = (page + 1).to_string();
        self.desired_scroll_offset = Some(self.page_top(page, self.zoom));
        self.mark_interacted();
    }

    fn drain_responses(&mut self, ctx: &egui::Context) {
        while let Ok(response) = self.responses.try_recv() {
            match response {
                RenderResponse::Opened { generation, info } if generation == self.generation => {
                    self.total_pages = info.total_pages;
                    self.page_sizes = info
                        .page_sizes
                        .into_iter()
                        .map(|size| Vec2::new(size.width, size.height))
                        .collect();
                    self.current_page = 0;
                    self.page_input = "1".to_string();
                    self.scroll_offset = 0.0;
                    self.prev_scroll_offset = 0.0;
                    self.desired_scroll_offset = Some(0.0);
                    self.is_loading = false;
                    self.error_message = None;
                    self.note_opened(u32::try_from(self.total_pages).unwrap_or(u32::MAX));
                }
                RenderResponse::Rendered {
                    generation,
                    page,
                    quality,
                    data,
                } if generation == self.generation => {
                    // Una pasada rápida nunca debe pisar una nítida ya lista.
                    if quality == RenderQuality::Fast
                        && let Some(view) = self.page_views.get(&page)
                        && view.generation == generation
                        && view.quality == RenderQuality::Sharp
                    {
                        continue;
                    }

                    self.pending.remove(&page);
                    let image = egui::ColorImage::from_rgba_unmultiplied(
                        [data.image.width, data.image.height],
                        &data.image.rgba,
                    );
                    let display_size = Vec2::new(data.display_width, data.display_height);

                    if let Some(view) = self.page_views.get_mut(&page) {
                        view.texture.set(image, egui::TextureOptions::LINEAR);
                        view.display_size = display_size;
                        view.quality = quality;
                        view.generation = generation;
                    } else {
                        let texture = ctx.load_texture(
                            format!("pdf_page_{page}"),
                            image,
                            egui::TextureOptions::LINEAR,
                        );
                        self.page_views.insert(
                            page,
                            PageView {
                                texture,
                                display_size,
                                quality,
                                generation,
                            },
                        );
                    }
                }
                RenderResponse::Cancelled {
                    generation,
                    page,
                    quality,
                } if generation == self.generation => {
                    // El worker la descartó por estar fuera de pantalla.
                    if self.pending.get(&page) == Some(&quality) {
                        self.pending.remove(&page);
                    }
                }
                RenderResponse::Error {
                    generation,
                    message,
                } if generation == self.generation => {
                    self.error_message = Some(message);
                    self.is_loading = false;
                }
                RenderResponse::Probed {
                    document_id,
                    metadata,
                } => {
                    self.probing.remove(&document_id);
                    self.apply_metadata(&document_id, &metadata);
                    self.refresh_library();
                }
                RenderResponse::ProbeFailed {
                    document_id,
                    message,
                } => {
                    self.probing.remove(&document_id);
                    self.mark_probe_failed(&document_id, &message);
                    self.refresh_library();
                }
                // Respuesta de una generación ya descartada: se ignora.
                _ => {}
            }
        }
    }

    /// Pasada rápida para lo visible ya; pasada nítida cuando el usuario se detiene.
    fn request_visible_pages(&mut self) {
        if self.total_pages == 0 || self.page_sizes.len() != self.total_pages {
            return;
        }

        let viewport = self.viewport_height.max(200.0);
        let offset = self.scroll_offset.max(0.0);
        let mut first = None;
        let mut last = 0usize;
        let mut y = 0.0;

        for page in 0..self.total_pages {
            let height = self.page_sizes[page].y * self.zoom;
            if first.is_none() && y + height >= offset {
                first = Some(page);
            }
            if y <= offset + viewport {
                last = page;
            }
            y += height + PAGE_GAP;
        }

        let first = first
            .unwrap_or(self.total_pages - 1)
            .min(self.total_pages - 1);
        let keep_min = first.saturating_sub(3);
        let keep_max = (last + 3).min(self.total_pages - 1);
        let from = first.saturating_sub(1);
        let to = (last + 1).min(self.total_pages - 1);

        // Publicar el rango ANTES de encolar: el worker lo usa para descartar.
        self.visible_range
            .store(pack_range(from, to), Ordering::Relaxed);

        self.page_views
            .retain(|&page, _| (keep_min..=keep_max).contains(&page));
        self.pending
            .retain(|&page, _| (keep_min..=keep_max).contains(&page));

        if self.page_views.len() > MAX_CACHED_PAGES {
            let center = (first + last) / 2;
            let mut keys: Vec<usize> = self.page_views.keys().copied().collect();
            keys.sort_by_key(|page| page.abs_diff(center));
            for page in keys.into_iter().skip(MAX_CACHED_PAGES) {
                self.page_views.remove(&page);
            }
        }

        let idle = self.last_interaction.elapsed() >= SHARP_DELAY;
        let generation = self.generation;
        let mut wanted: Vec<(usize, usize, RenderQuality)> = Vec::new(); // (prioridad, página, calidad)

        for page in from..=to {
            let view_state = self.page_views.get(&page);

            let needs_fast = match view_state {
                None => true,
                Some(view) => view.generation != generation,
            };

            if needs_fast {
                if self.pending.get(&page) != Some(&RenderQuality::Fast) {
                    wanted.push((page.abs_diff(self.current_page), page, RenderQuality::Fast));
                }
                continue;
            }

            let is_fast = view_state.is_some_and(|view| view.quality == RenderQuality::Fast);
            if is_fast && idle && !self.pending.contains_key(&page) {
                wanted.push((page.abs_diff(self.current_page), page, RenderQuality::Sharp));
            }
        }

        // La página actual primero: es la que el usuario está leyendo.
        wanted.sort_by_key(|(priority, _, _)| *priority);

        for (_, page, quality) in wanted {
            let _ = self.requests.send(RenderRequest::Render {
                page,
                zoom: self.zoom,
                theme: self.page_theme,
                quality,
                generation,
            });
            self.pending.insert(page, quality);
        }
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        let editing_page =
            ctx.memory(|memory| memory.focused() == Some(egui::Id::new(PAGE_INPUT_ID)));
        let mut consume_wheel = false;

        ctx.input(|input| {
            if input.key_pressed(egui::Key::Escape) {
                self.screen = Screen::Library;
            }

            if input.modifiers.ctrl && input.key_pressed(egui::Key::O) {
                self.open_file_dialog();
            }

            if self.total_pages == 0 {
                return;
            }

            if input.modifiers.ctrl && input.raw_scroll_delta.y != 0.0 {
                let delta = input.raw_scroll_delta.y.clamp(-300.0, 300.0);
                let next = self.zoom * (delta * 0.0015).exp();
                self.set_zoom(next);
                consume_wheel = true;
            }

            if input.modifiers.ctrl
                && (input.key_pressed(egui::Key::Plus) || input.key_pressed(egui::Key::Equals))
            {
                let zoom = self.zoom + 0.15;
                self.set_zoom(zoom);
            }
            if input.modifiers.ctrl && input.key_pressed(egui::Key::Minus) {
                let zoom = self.zoom - 0.15;
                self.set_zoom(zoom);
            }
            if input.modifiers.ctrl && input.key_pressed(egui::Key::Num0) {
                self.set_zoom(1.0);
            }

            if editing_page {
                return;
            }

            if (input.key_pressed(egui::Key::ArrowRight) || input.key_pressed(egui::Key::PageDown))
                && self.current_page + 1 < self.total_pages
            {
                let page = self.current_page + 1;
                self.goto_page(page);
            }
            if (input.key_pressed(egui::Key::ArrowLeft) || input.key_pressed(egui::Key::PageUp))
                && self.current_page > 0
            {
                let page = self.current_page - 1;
                self.goto_page(page);
            }
            if input.key_pressed(egui::Key::Home) && self.current_page > 0 {
                self.goto_page(0);
            }
            if input.key_pressed(egui::Key::End) && self.current_page + 1 < self.total_pages {
                let page = self.total_pages - 1;
                self.goto_page(page);
            }
        });

        if consume_wheel {
            // Evita que la rueda con Ctrl también desplace el ScrollArea.
            ctx.input_mut(|input| {
                input.smooth_scroll_delta = Vec2::ZERO;
            });
        }

        ctx.input(|input| {
            if let Some(file) = input.raw.dropped_files.first()
                && let Some(path) = &file.path
            {
                let is_pdf = path
                    .extension()
                    .and_then(|extension| extension.to_str())
                    .is_some_and(|extension| extension.eq_ignore_ascii_case("pdf"));
                if is_pdf {
                    self.open_file(path);
                } else {
                    self.error_message = Some("El archivo soltado no es un PDF (.pdf)".to_string());
                }
            }
        });
    }

    fn handle_toolbar_action(&mut self, action: ToolbarAction) {
        match action {
            ToolbarAction::OpenFile => self.open_file_dialog(),
            ToolbarAction::ToggleSidebar => self.sidebar_open = !self.sidebar_open,
            ToolbarAction::PrevPage => {
                if self.current_page > 0 {
                    let page = self.current_page - 1;
                    self.goto_page(page);
                }
            }
            ToolbarAction::NextPage => {
                if self.current_page + 1 < self.total_pages {
                    let page = self.current_page + 1;
                    self.goto_page(page);
                }
            }
            ToolbarAction::FirstPage => self.goto_page(0),
            ToolbarAction::LastPage => {
                if self.total_pages > 0 {
                    self.goto_page(self.total_pages - 1);
                }
            }
            ToolbarAction::SetPage(page) => self.goto_page(page),
            ToolbarAction::ZoomIn => {
                let zoom = self.zoom + 0.15;
                self.set_zoom(zoom);
            }
            ToolbarAction::ZoomOut => {
                let zoom = self.zoom - 0.15;
                self.set_zoom(zoom);
            }
            ToolbarAction::ResetZoom => self.set_zoom(1.0),
            ToolbarAction::FitWidth => {
                if let Some(width) = self.page_sizes.get(self.current_page) {
                    let available = (self.viewport_width - 80.0).max(200.0);
                    let zoom = available / width.x.max(1.0);
                    self.set_zoom(zoom);
                    self.desired_scroll_offset = Some(self.page_top(self.current_page, self.zoom));
                }
            }
            ToolbarAction::ChangeTheme(theme) => {
                self.page_theme = theme;
                self.invalidate_render_cache();
            }
        }
    }
}

impl WofficesApp {
    fn update_reader(&mut self, ctx: &egui::Context) {
        // Detectar movimiento/rueda/ratón para retractar la pasada nítida.
        let scroll_moved = (self.scroll_offset - self.prev_scroll_offset).abs() > 0.5;
        let pointer_active = ctx.input(|input| {
            input.pointer.any_down()
                || input.smooth_scroll_delta != Vec2::ZERO
                || input.raw_scroll_delta != Vec2::ZERO
        });
        if scroll_moved || pointer_active {
            self.mark_interacted();
        }
        self.prev_scroll_offset = self.scroll_offset;

        let page_input_focused =
            ctx.memory(|memory| memory.focused() == Some(egui::Id::new(PAGE_INPUT_ID)));
        if !page_input_focused && self.total_pages > 0 {
            self.page_input = (self.current_page + 1).to_string();
        }

        self.handle_shortcuts(ctx);

        let has_document = self.total_pages > 0;
        let doc_name = self
            .current_path
            .as_ref()
            .and_then(|path| path.file_name())
            .and_then(|name| name.to_str())
            .map(str::to_string);

        let action = egui::TopBottomPanel::top("top_toolbar")
            .frame(
                egui::Frame::none()
                    .fill(Theme::BG_SURFACE)
                    .stroke(egui::Stroke::new(1.0_f32, Theme::BORDER_SUBTLE))
                    .inner_margin(egui::Margin::symmetric(14.0, 10.0)),
            )
            .show(ctx, |ui| {
                render_toolbar(
                    ui,
                    has_document,
                    doc_name.as_deref(),
                    self.current_page,
                    self.total_pages,
                    self.zoom,
                    self.page_theme,
                    self.sidebar_open,
                    &mut self.page_input,
                )
            })
            .inner;

        if let Some(action) = action {
            self.handle_toolbar_action(action);
        }

        egui::TopBottomPanel::bottom("bottom_status_bar")
            .frame(
                egui::Frame::none()
                    .fill(Theme::BG_SURFACE)
                    .stroke(egui::Stroke::new(1.0_f32, Theme::BORDER_SUBTLE))
                    .inner_margin(egui::Margin::symmetric(14.0, 6.0)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if let Some(error) =
                        self.init_error.as_deref().or(self.error_message.as_deref())
                    {
                        ui.colored_label(Theme::DANGER, error);
                    } else if self.is_loading {
                        ui.label(
                            egui::RichText::new("Abriendo el documento…")
                                .size(11.5)
                                .color(Theme::TEXT_SECONDARY),
                        );
                    } else if has_document {
                        ui.label(
                            egui::RichText::new(format!(
                                "Desplazamiento continuo  ·  Página {} de {}  ·  Zoom {} %",
                                self.current_page + 1,
                                self.total_pages,
                                (self.zoom * 100.0).round() as i32
                            ))
                            .size(11.5)
                            .color(Theme::TEXT_SECONDARY),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                egui::RichText::new(format!(
                                    "PDFium 64 bits  ·  {}",
                                    reader_theme_label(self.page_theme)
                                ))
                                .size(11.0)
                                .color(Theme::TEXT_MUTED),
                            );
                        });
                    } else {
                        ui.label(
                            egui::RichText::new("Listo  ·  Esperando un documento PDF")
                                .size(11.5)
                                .color(Theme::TEXT_MUTED),
                        );
                    }
                });
            });

        if has_document && self.sidebar_open {
            egui::SidePanel::left("left_sidebar")
                .resizable(false)
                .default_width(170.0)
                .frame(
                    egui::Frame::none()
                        .fill(Theme::BG_SURFACE)
                        .stroke(egui::Stroke::new(1.0_f32, Theme::BORDER_SUBTLE))
                        .inner_margin(egui::Margin::symmetric(8.0, 8.0)),
                )
                .show(ctx, |ui| {
                    if let Some(selected) = render_outline(ui, self.total_pages, self.current_page)
                    {
                        self.goto_page(selected);
                    }
                });
        }

        // Calcular visibilidad con el viewport de la última frame; se corrige abajo.
        self.request_visible_pages();

        let scroll_to = self.desired_scroll_offset.take();
        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(Theme::BG_CANVAS))
            .show(ctx, |ui| {
                if has_document {
                    let output: CanvasOutput = render_canvas(
                        ui,
                        &self.page_sizes,
                        self.zoom,
                        &self.page_views,
                        self.current_page,
                        self.total_pages,
                        scroll_to,
                    );
                    self.scroll_offset = output.scroll_offset;
                    self.viewport_height = output.viewport_height;
                    self.viewport_width = output.viewport_width;
                } else if render_empty_state(ui) {
                    self.open_file_dialog();
                }
            });

        // En modo continuo el indicador sigue a la hoja que encabeza el viewport.
        if has_document && scroll_to.is_none() {
            let mut visible_page = self.current_page;
            let mut y = 0.0;
            for page in 0..self.total_pages {
                let height = self.page_sizes[page].y * self.zoom;
                if y + height > self.scroll_offset + 4.0 {
                    visible_page = page;
                    break;
                }
                y += height + PAGE_GAP;
            }
            if visible_page != self.current_page {
                self.current_page = visible_page;
            }
        }
    }

    fn update_library(&mut self, ctx: &egui::Context) {
        self.handle_library_shortcuts(ctx);
        self.probe_unresolved();

        let documents = self.library_documents();
        match render_library(ctx, &mut self.library_view, &documents, self.importing) {
            Some(LibraryAction::Open(id)) => self.open_document_by_id(&id),
            Some(LibraryAction::Import) => self.import_folder(),
            None => {}
        }

        self.render_library_notice(ctx);
    }

    fn render_library_notice(&self, ctx: &egui::Context) {
        let error = self.catalog_error.as_deref();
        let status = self.import_status.as_deref();
        let Some(message) = error.or(status) else {
            return;
        };
        let color = if error.is_some() {
            Theme::DANGER
        } else {
            Theme::TEXT_SECONDARY
        };

        egui::Area::new(egui::Id::new("library_notice"))
            .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-16.0, -44.0))
            .show(ctx, |ui| {
                egui::Frame::none()
                    .fill(Theme::BG_CARD)
                    .stroke(egui::Stroke::new(1.0_f32, Theme::BORDER_CARD))
                    .rounding(egui::Rounding::same(7.0))
                    .inner_margin(egui::Margin::symmetric(12.0, 8.0))
                    .show(ui, |ui| {
                        ui.label(egui::RichText::new(message).size(11.0).color(color));
                    });
            });
    }
}

impl eframe::App for WofficesApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.drain_responses(ctx);
        self.drain_import_events();

        if self.screen == Screen::Reader {
            self.update_reader(ctx);
        } else {
            self.update_library(ctx);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

    /// Directorio temporal con limpieza RAII, sin dependencias externas.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(prefix: &str) -> Self {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|elapsed| elapsed.as_nanos())
                .unwrap_or(0);
            let path =
                std::env::temp_dir().join(format!("{prefix}-{}-{nanos}", std::process::id()));
            std::fs::create_dir_all(&path).expect("Should create temp dir");
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn plans_and_applies_a_folder_import() {
        let temp = TempDir::new("woffices-app-import");
        let source = temp.path().join("source");
        std::fs::create_dir_all(&source).expect("Should create source dir");

        std::fs::write(source.join("a.pdf"), b"%PDF-1.4 first").expect("Should write a.pdf");
        std::fs::write(source.join("b.pdf"), b"%PDF-1.4 first").expect("Should write b.pdf");
        std::fs::write(source.join("notes.txt"), b"ignore me").expect("Should write notes.txt");

        let catalog =
            CatalogStore::open(temp.path().join("catalog.redb")).expect("Should open catalog");

        let first = import_into(&catalog, &source).expect("First import should succeed");
        assert_eq!(first.added, 1);
        assert_eq!(first.duplicates, 1);
        assert_eq!(first.unchanged, 0);

        let second = import_into(&catalog, &source).expect("Second import should succeed");
        assert_eq!(second.added, 0);
        assert_eq!(second.duplicates, 1);
        assert_eq!(second.unchanged, 1);

        // Se modifica el documento primario, sea cual sea el orden del escaneo.
        let records = catalog.list_documents().expect("Should list documents");
        assert_eq!(records.len(), 1);
        let primary = PathBuf::from(&records[0].path);
        std::fs::write(&primary, b"%PDF-1.4 second").expect("Should update primary");

        let third = import_into(&catalog, &source).expect("Third import should succeed");
        assert_eq!(third.updated, 1);
        assert_eq!(third.duplicates, 1);
        assert_eq!(third.unchanged, 0);

        let records = catalog.list_documents().expect("Should list documents");
        assert_eq!(records.len(), 1);
    }
}
