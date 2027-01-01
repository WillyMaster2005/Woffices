//! Pruebas unitarias de utilidades de pp.

use std::time::{SystemTime, UNIX_EPOCH};

use super::folder_tree::build_folder_tree;
use super::library_helpers::{
    LibraryShortcut, library_shortcut, matches_parsed_filters, reached_last_page, reconcile_into,
    rename_tag_in_vec, selection_rects_for_pages,
};
use super::*;
use woffices_core::TextPoint;
use woffices_search::parse_query;

/// Directorio temporal con limpieza RAII, sin dependencias externas.
struct TempDir(PathBuf);

impl TempDir {
    fn new(prefix: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|elapsed| elapsed.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!("{prefix}-{}-{nanos}", std::process::id()));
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
fn evictions_never_drop_the_visible_range_or_its_neighbors() {
    // Tres visibles nítidas de 16 Mpx superan el presupuesto de 32 Mpx: la
    // vecina pedida no se expulsa aunque el total siga por encima.
    let views = [(49, 4), (50, 16), (51, 16), (52, 16), (53, 4), (54, 16)];
    let evicted = plan_evictions(&views, 49..=53, 50..=52, 32, 4);
    assert_eq!(evicted, vec![54]);

    // Si todas las hojas son visibles o vecinas, no se expulsa ninguna.
    let views = [(50, 16), (51, 16), (52, 16)];
    assert!(plan_evictions(&views, 49..=53, 50..=52, 32, 4).is_empty());
}

#[test]
fn evictions_drop_the_farthest_pages_first() {
    // Con el presupuesto al 300 %, salen primero las más lejanas al centro
    // (135 y 105), no la más cercana (50), que se queda en caché.
    let views = [(50, 5), (70, 5), (71, 5), (105, 5), (135, 5)];
    let evicted = plan_evictions(&views, 70..=71, 70..=71, 15, 2);
    assert_eq!(evicted, vec![135, 105]);
}

#[test]
fn evictions_stop_at_the_minimum_cached_pages() {
    let views = [(50, 100), (70, 100), (71, 100)];
    let evicted = plan_evictions(&views, 70..=71, 70..=71, 10, 2);
    assert_eq!(evicted, vec![50]);
}

#[test]
fn wheel_scroll_starts_from_the_visible_offset() {
    let current = egui::vec2(0.0, 100.0);
    let target = accumulate_wheel_target(current, None, egui::vec2(0.0, 120.0));
    assert_eq!(target, egui::vec2(0.0, -20.0));
}

#[test]
fn wheel_scroll_accumulates_fast_spins_without_the_visual_offset() {
    // La posición visible se queda en 100 mientras el objetivo ya va muy
    // por delante: el evento nuevo parte del objetivo, no de la vista.
    let current = egui::vec2(0.0, 100.0);
    let pending = Some(egui::vec2(0.0, 1800.0));
    let target = accumulate_wheel_target(current, pending, egui::vec2(0.0, 120.0));
    assert_eq!(target, egui::vec2(0.0, 1680.0));
}

#[test]
fn restores_a_saved_position_within_the_document() {
    assert_eq!(clamp_position(5, 1.25, 900.0, 10), Some((5, 1.25, 900.0)));
    // Página y zoom fuera de rango se recortan, no rompen el lector.
    assert_eq!(clamp_position(42, 9.0, -3.0, 10), Some((9, 4.0, 0.0)));
    // Un zoom no finito vuelve al 100 %.
    assert_eq!(clamp_position(0, f32::NAN, 10.0, 10), Some((0, 1.0, 10.0)));
    // Sin páginas no hay nada que restaurar.
    assert_eq!(clamp_position(0, 1.0, 0.0, 0), None);
}

#[test]
fn library_shortcuts_follow_the_prototype() {
    let plain = egui::Modifiers::NONE;
    assert_eq!(
        library_shortcut(egui::Key::Enter, plain, false),
        Some(LibraryShortcut::OpenSelected)
    );
    assert_eq!(
        library_shortcut(egui::Key::Escape, plain, false),
        Some(LibraryShortcut::CloseDetails)
    );
    assert_eq!(
        library_shortcut(egui::Key::Space, plain, false),
        Some(LibraryShortcut::QuickLook)
    );
    assert_eq!(
        library_shortcut(egui::Key::Num1, egui::Modifiers::CTRL, false),
        Some(LibraryShortcut::Grid)
    );
    assert_eq!(
        library_shortcut(egui::Key::Num2, egui::Modifiers::CTRL, false),
        Some(LibraryShortcut::List)
    );
    // Mientras se escribe, «Enter» y «Esc» son del campo de texto.
    assert_eq!(library_shortcut(egui::Key::Enter, plain, true), None);
    assert_eq!(library_shortcut(egui::Key::Escape, plain, true), None);
    // Las combinaciones con «Ctrl» siguen activas con el foco en el campo.
    assert_eq!(
        library_shortcut(egui::Key::O, egui::Modifiers::CTRL, true),
        Some(LibraryShortcut::Import)
    );
    // «Ctrl+A» selecciona todo solo cuando no se está escribiendo.
    assert_eq!(
        library_shortcut(egui::Key::A, egui::Modifiers::CTRL, false),
        Some(LibraryShortcut::SelectAll)
    );
    assert_eq!(
        library_shortcut(egui::Key::A, egui::Modifiers::CTRL, true),
        None
    );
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

#[test]
fn reconciliation_marks_missing_and_reattaches_a_moved_file() {
    let temp = TempDir::new("woffices-app-reconcile");
    let source = temp.path().join("source");
    std::fs::create_dir_all(&source).expect("Should create source dir");
    std::fs::write(source.join("a.pdf"), b"%PDF-1.4 a").expect("Should write a.pdf");
    std::fs::write(source.join("b.pdf"), b"%PDF-1.4 b").expect("Should write b.pdf");

    let catalog =
        CatalogStore::open(temp.path().join("catalog.redb")).expect("Should open catalog");
    import_into(&catalog, &source).expect("Import should succeed");

    let roots = [source.clone()];
    let options = ScanOptions::default();
    let quiet = reconcile_into(&catalog, &roots, &options).expect("Reconcile should succeed");
    assert_eq!((quiet.missing, quiet.moved, quiet.stale), (0, 0, 0));

    // Un archivo se borra y el otro se mueve a una subcarpeta.
    std::fs::remove_file(source.join("a.pdf")).expect("Should delete a.pdf");
    let moved = source.join("sub");
    std::fs::create_dir_all(&moved).expect("Should create sub dir");
    std::fs::rename(source.join("b.pdf"), moved.join("b-renombrado.pdf"))
        .expect("Should move b.pdf");

    let summary = reconcile_into(&catalog, &roots, &options).expect("Reconcile should succeed");
    assert_eq!(summary.missing, 1);
    assert_eq!(summary.moved, 1);

    let records = catalog.list_documents().expect("Should list documents");
    assert_eq!(records.len(), 2, "la reconciliación no crea fichas");
    let missing = records
        .iter()
        .find(|record| record.title == "a")
        .expect("Should keep a.pdf");
    assert_eq!(missing.status, DocumentStatus::Missing);

    let reattached = records
        .iter()
        .find(|record| record.title == "b")
        .expect("Should keep b.pdf");
    assert!(
        reattached.path.ends_with("b-renombrado.pdf"),
        "{}",
        reattached.path
    );
    assert!(!reattached.path.contains(r"\\?\"), "{}", reattached.path);
    assert_ne!(reattached.status, DocumentStatus::Missing);

    // Una segunda pasada no repite avisos.
    let again = reconcile_into(&catalog, &roots, &options).expect("Reconcile should succeed");
    assert_eq!((again.missing, again.moved, again.stale), (0, 0, 0));
}

#[test]
fn reconciliation_reattaches_one_hundred_moved_files_preserving_tags_and_progress() {
    use woffices_store::ReadingStateRecord;

    let temp = TempDir::new("woffices-app-reconcile-100");
    let source = temp.path().join("source");
    std::fs::create_dir_all(&source).expect("Should create source dir");

    for idx in 0..100_usize {
        let content = format!("%PDF-1.4\n% doc-{idx:03}\n");
        std::fs::write(source.join(format!("doc-{idx:03}.pdf")), content.as_bytes())
            .expect("Should write pdf");
    }

    let catalog =
        CatalogStore::open(temp.path().join("catalog.redb")).expect("Should open catalog");
    import_into(&catalog, &source).expect("Import should succeed");

    let initial = catalog.list_documents().expect("Should list initial");
    assert_eq!(initial.len(), 100);

    let mut expected = std::collections::HashMap::new();
    for (idx, record) in initial.iter().enumerate() {
        let tags = vec![format!("lote-{}", idx % 5), "m4".to_owned()];
        assert!(
            catalog
                .set_tags(&record.id, &tags, "2026-12-26T14:00:00Z")
                .expect("Should set tags")
        );
        let page = u32::try_from((idx % 20) + 1).expect("page fits u32");
        catalog
            .save_reading_state(&ReadingStateRecord {
                document_id: record.id.clone(),
                page,
                scroll_offset: (idx as f32) * 1.5,
                zoom: 1.25,
                updated_at: "2026-12-26T14:00:00Z".to_owned(),
            })
            .expect("Should save reading state");
        expected.insert(record.id.clone(), (record.content_hash.clone(), tags, page));
    }

    let moved_dir = source.join("archivados");
    std::fs::create_dir_all(&moved_dir).expect("Should create archivados dir");
    for idx in 0..100_usize {
        let name = format!("doc-{idx:03}.pdf");
        std::fs::rename(source.join(&name), moved_dir.join(&name)).expect("Should move pdf");
    }

    let roots = [source];
    let summary = reconcile_into(&catalog, &roots, &ScanOptions::default())
        .expect("Reconcile should succeed");
    assert_eq!(summary.moved, 100);
    assert_eq!(summary.missing, 0);
    assert_eq!(summary.added, 0);

    let after = catalog.list_documents().expect("Should list after");
    assert_eq!(after.len(), 100);
    for record in &after {
        assert_ne!(record.status, DocumentStatus::Missing);
        assert!(
            record.path.contains("archivados"),
            "ruta no actualizada: {}",
            record.path
        );
        let (hash, tags, page) = expected.get(&record.id).expect("id must be preserved");
        assert_eq!(&record.content_hash, hash);
        assert_eq!(&record.tags, tags);
        let state = catalog
            .get_reading_state(&record.id)
            .expect("Should read state")
            .expect("Reading state must be preserved");
        assert_eq!(state.page, *page);
    }
}

#[test]
fn reconciliation_imports_new_files_and_content_changes() {
    let temp = TempDir::new("woffices-app-reconcile-import");
    let source = temp.path().join("source");
    std::fs::create_dir_all(&source).expect("Should create source dir");
    let catalog =
        CatalogStore::open(temp.path().join("catalog.redb")).expect("Should open catalog");
    let roots = [source.clone()];
    let options = ScanOptions::default();

    // Una raíz configurada sobre un catálogo vacío debe indexar sus PDF.
    std::fs::write(source.join("nuevo.pdf"), b"%PDF-1.4 nuevo").expect("Should write nuevo.pdf");
    let first = reconcile_into(&catalog, &roots, &options).expect("Reconcile should succeed");
    assert_eq!(first.added, 1);
    assert_eq!(first.updated, 0);
    let records = catalog.list_documents().expect("Should list documents");
    assert_eq!(records.len(), 1);

    let quiet = reconcile_into(&catalog, &roots, &options).expect("Reconcile should succeed");
    assert_eq!((quiet.added, quiet.updated), (0, 0));

    // Un cambio de contenido deja la ficha pendiente de releer.
    std::fs::write(source.join("nuevo.pdf"), b"%PDF-1.4 cambiado").expect("Should update");
    let changed = reconcile_into(&catalog, &roots, &options).expect("Reconcile should succeed");
    assert_eq!(changed.updated, 1);
    let records = catalog.list_documents().expect("Should list documents");
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].status, DocumentStatus::Pending);
}

#[test]
fn save_rgba_png_writes_valid_png_via_tmp_file() {
    let temp = TempDir::new("woffices-save-rgba-png");
    let target = temp.path().join("extract.png");
    let image = woffices_core::RasterImage {
        width: 2,
        height: 2,
        rgba: vec![
            255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255,
        ],
    };

    WofficesApp::save_rgba_png(&target, &image).expect("Should write PNG via .png.tmp");

    assert!(target.exists());
    assert!(!target.with_extension("png.tmp").exists());
    let bytes = std::fs::read(&target).expect("Should read output PNG");
    assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
}

#[test]
fn prune_and_prioritize_uploads_drops_skipped_slides_and_moves_current_first() {
    let make_upload = |page: usize, generation: u64, next: usize| PendingUpload {
        page,
        quality: RenderQuality::Sharp,
        generation,
        data: woffices_core::RasterImage {
            width: 1,
            height: 1,
            rgba: vec![255, 255, 255, 255],
        },
        display_width: 1.0,
        display_height: 1.0,
        bands: 2,
        next,
        uploaded: Vec::new(),
    };

    let mut queue = VecDeque::from([
        make_upload(2, 10, 0),
        make_upload(11, 10, 0),
        make_upload(10, 10, 0),
        make_upload(9, 9, 0),
    ]);
    let mut pending = FxHashMap::from_iter([
        (2, RenderQuality::Sharp),
        (9, RenderQuality::Sharp),
        (10, RenderQuality::Sharp),
        (11, RenderQuality::Sharp),
    ]);

    reader_render::prune_and_prioritize_uploads(&mut queue, &mut pending, 10, Some(10));

    let pages: Vec<usize> = queue.iter().map(|job| job.page).collect();
    assert_eq!(pages, vec![10, 11]);
    assert!(!pending.contains_key(&2));
    assert!(!pending.contains_key(&9));
    assert!(pending.contains_key(&10));
    assert!(pending.contains_key(&11));

    // Si el frente ya empezó a subir franjas, no se interrumpe.
    let mut in_progress = VecDeque::from([make_upload(11, 10, 1), make_upload(10, 10, 0)]);
    reader_render::prune_and_prioritize_uploads(&mut in_progress, &mut pending, 10, Some(10));
    let pages: Vec<usize> = in_progress.iter().map(|job| job.page).collect();
    assert_eq!(pages, vec![11, 10]);
}

#[test]
fn prune_and_prioritize_window_keeps_book_spread_and_preload() {
    let make_upload = |page: usize, generation: u64, next: usize| PendingUpload {
        page,
        quality: RenderQuality::Sharp,
        generation,
        data: woffices_core::RasterImage {
            width: 1,
            height: 1,
            rgba: vec![255, 255, 255, 255],
        },
        display_width: 1.0,
        display_height: 1.0,
        bands: 1,
        next,
        uploaded: Vec::new(),
    };
    let mut queue = VecDeque::from([
        make_upload(10, 5, 0),
        make_upload(4, 5, 0),
        make_upload(2, 5, 0),
        make_upload(1, 5, 0),
        make_upload(0, 5, 0),
    ]);
    let mut pending = FxHashMap::from_iter([
        (0, RenderQuality::Sharp),
        (1, RenderQuality::Sharp),
        (2, RenderQuality::Sharp),
        (4, RenderQuality::Sharp),
        (10, RenderQuality::Sharp),
    ]);
    // Pliego actual [1,2] (índice 0-based), ventana [0..=4] con prioridad 1.
    reader_render::prune_and_prioritize_window(&mut queue, &mut pending, 5, Some((0, 4, 1)));
    let pages: Vec<usize> = queue.iter().map(|job| job.page).collect();
    assert_eq!(pages, vec![1, 4, 2, 0]);
    assert!(!pending.contains_key(&10));
    assert!(pending.contains_key(&4));
}

#[test]
fn page_export_filename_uses_stem_and_one_based_page() {
    assert_eq!(
        page_export_filename(Some(Path::new(r"C:\docs\informe.pdf")), 0),
        "informe - p1.png"
    );
    assert_eq!(
        page_export_filename(Some(Path::new("manual.v2.pdf")), 11),
        "manual.v2 - p12.png"
    );
    assert_eq!(page_export_filename(None, 2), "documento - p3.png");
}

#[test]
fn reached_last_page_handles_single_and_two_page_modes() {
    assert!(!reached_last_page(0, 0, false));
    assert!(!reached_last_page(0, 1, false));
    assert!(!reached_last_page(0, 1, true));
    assert!(!reached_last_page(8, 10, false));
    assert!(reached_last_page(9, 10, false));
    assert!(!reached_last_page(7, 10, true));
    assert!(reached_last_page(8, 10, true));
}

#[test]
fn backup_default_filename_uses_rfc3339_date_prefix() {
    assert_eq!(
        backup_default_filename("2026-12-25T16:30:00Z"),
        "woffices-respaldo-2026-12-25.json"
    );
    assert_eq!(backup_default_filename(""), "woffices-respaldo.json");
}

#[test]
fn matches_parsed_filters_handles_is_tag_date_and_path() {
    let mut record = DocumentRecord::new_pending(
        DocumentId::new("doc-1"),
        PathBuf::from(r"C:\Libros\Rust\Arquitectura.pdf"),
        "hash".to_owned(),
        2048,
        0,
        "2026-06-15T10:00:00Z".to_owned(),
    );
    record.favorite = true;
    record.read = true;
    record.scanned = true;
    record.status = DocumentStatus::Failed;
    record.tags = vec!["Arquitectura".to_owned()];

    let ok = parse_query(
            "is:favorite is:read is:scanned is:failed tag:arquitectura after:2026-06-01 before:2026-06-30 path:rust",
        )
        .expect("parse");
    assert!(matches_parsed_filters(&record, &ok));

    assert!(!matches_parsed_filters(
        &record,
        &parse_query("is:unread").expect("parse")
    ));
    assert!(!matches_parsed_filters(
        &record,
        &parse_query("is:missing").expect("parse")
    ));
    assert!(!matches_parsed_filters(
        &record,
        &parse_query("after:2026-06-16").expect("parse")
    ));
    assert!(!matches_parsed_filters(
        &record,
        &parse_query("before:2026-06-14").expect("parse")
    ));
    assert!(!matches_parsed_filters(
        &record,
        &parse_query("tag:otro").expect("parse")
    ));
    assert!(!matches_parsed_filters(
        &record,
        &parse_query("path:novelas").expect("parse")
    ));
}

#[test]
fn build_folder_tree_compacts_chains_and_respects_nested_roots() {
    let make_doc = |id: &str, path: &str| {
        DocumentRecord::new_pending(
            DocumentId::new(id),
            PathBuf::from(path),
            format!("hash-{id}"),
            100,
            0,
            "2026-12-25T10:00:00Z".to_owned(),
        )
    };
    let roots = vec![
        PathBuf::from(r"C:\Users\Ana\Documents"),
        PathBuf::from(r"C:\Users\Ana\Documents\Work"),
        PathBuf::from(r"C:\Empty"),
    ];
    let records = vec![
        make_doc(
            "d1",
            r"C:\Users\Ana\Documents\Image-Line\FL Studio\Settings\Hardware\MiniLab\guide.pdf",
        ),
        make_doc(
            "d2",
            r"C:\Users\Ana\Documents\Image-Line\FL Studio\Settings\Hardware\KeyLab\guide.pdf",
        ),
        make_doc("d3", r"C:\Users\Ana\Documents\Libros\novela.pdf"),
        make_doc("d4", r"C:\Users\Ana\Documents\Work\report.pdf"),
        make_doc("d5", r"D:\Outside\other.pdf"),
    ];

    let nodes = build_folder_tree(&roots, &records);
    let summary: Vec<(&str, &str, usize, bool, usize)> = nodes
        .iter()
        .map(|n| {
            (
                n.label.as_str(),
                n.path.as_str(),
                n.depth,
                n.has_children,
                n.count,
            )
        })
        .collect();
    assert_eq!(
        summary,
        vec![
            ("Documents", r"C:\Users\Ana\Documents", 0, true, 3),
            (
                "Image-Line / FL Studio / Settings / Hardware",
                r"C:\Users\Ana\Documents\Image-Line\FL Studio\Settings\Hardware",
                1,
                true,
                2,
            ),
            (
                "KeyLab",
                r"C:\Users\Ana\Documents\Image-Line\FL Studio\Settings\Hardware\KeyLab",
                2,
                false,
                1,
            ),
            (
                "MiniLab",
                r"C:\Users\Ana\Documents\Image-Line\FL Studio\Settings\Hardware\MiniLab",
                2,
                false,
                1,
            ),
            ("Libros", r"C:\Users\Ana\Documents\Libros", 1, false, 1),
            ("Work", r"C:\Users\Ana\Documents\Work", 0, false, 1),
        ]
    );
}

#[test]
fn rename_tag_in_vec_merges_duplicates_and_updates_case() {
    let mut tags = vec!["rust".to_owned(), "Redes".to_owned()];
    assert!(rename_tag_in_vec(&mut tags, "rust", "Rust"));
    assert_eq!(tags, vec!["Rust", "Redes"]);

    let mut dup = vec!["Vieja".to_owned(), "Nueva".to_owned()];
    assert!(rename_tag_in_vec(&mut dup, "Vieja", "nueva"));
    assert_eq!(dup, vec!["Nueva"]);

    let mut untouched = vec!["Otra".to_owned()];
    assert!(!rename_tag_in_vec(&mut untouched, "Falta", "Nueva"));
    assert_eq!(untouched, vec!["Otra"]);
}

#[test]
fn selection_rects_include_last_and_single_chars() {
    let chars: Vec<woffices_core::TextChar> = "MAL"
        .chars()
        .enumerate()
        .map(|(i, ch)| woffices_core::TextChar {
            ch,
            x: 10.0 + (i as f32) * 8.0,
            y: 20.0,
            width: 8.0,
            height: 12.0,
            style: woffices_core::TextStyle::default(),
        })
        .collect();
    let mut page_texts = FxHashMap::default();
    page_texts.insert(
        0,
        PageText {
            chars,
            font_names: Vec::new(),
        },
    );

    // Selección completa: incluye la 'L' final (x=10..34, ancho=24).
    let full = TextSelection {
        anchor: TextPoint::new(0, 0),
        focus: TextPoint::new(0, 2),
    };
    let rects = selection_rects_for_pages(full, &page_texts);
    assert_eq!(rects.len(), 1);
    assert_eq!(rects[0].0, 0);
    assert_eq!(rects[0].1.x, 10.0);
    assert_eq!(rects[0].1.width, 24.0);

    // Selección de un solo carácter: no se descarta.
    let single = TextSelection {
        anchor: TextPoint::new(0, 2),
        focus: TextPoint::new(0, 2),
    };
    let single_rects = selection_rects_for_pages(single, &page_texts);
    assert_eq!(single_rects.len(), 1);
    assert_eq!(single_rects[0].1.x, 26.0);
    assert_eq!(single_rects[0].1.width, 8.0);
}

fn synth_library_doc(idx: usize) -> LibraryDocument {
    LibraryDocument {
        id: format!("d-{idx}"),
        title: format!("Título de libro {idx}.pdf"),
        author: Some("Autor".to_owned()),
        path: format!(r"C:\docs\carpeta\libro_{idx}.pdf"),
        page_count: 100,
        size_bytes: 4096,
        status: woffices_core::DocumentStatus::Ready,
        favorite: false,
        last_opened_at: None,
        added_at: "2026-12-31T00:00:00Z".to_owned(),
        tags: Vec::new(),
        reading_page: None,
        scanned: false,
        failure: None,
        read: false,
        content_hash: String::new(),
        text_source: woffices_core::TextSource::Native,
        ocr_engine: None,
        ocr_lang: None,
        text_chars: 0,
    }
}

#[test]
fn tab_entries_cache_matches_linear_lookup_and_reuses_buffer() {
    let mut docs: Vec<LibraryDocument> = (0..5_000).map(synth_library_doc).collect();
    let index_by_path = super::library_actions::build_doc_index_by_path(&docs);
    let mut tabs = crate::tabs::Tabs::default();
    for i in (0..14).map(|k| k * 350) {
        // Mezcla de mayúsculas para confirmar insensibilidad de caso en Windows.
        tabs.push(crate::tabs::Tab::new(PathBuf::from(format!(
            r"c:\DOCS\CARPETA\LIBRO_{i}.PDF"
        ))));
    }
    tabs.push(crate::tabs::Tab::new(PathBuf::from(
        r"C:\externos\Guia Externa.pdf",
    )));

    let legacy: Vec<(String, String)> = tabs
        .items()
        .iter()
        .map(|tab| {
            let path_str = tab.path.display().to_string();
            let title = docs
                .iter()
                .find(|doc| doc.path.eq_ignore_ascii_case(&path_str))
                .map(|doc| woffices_ui::clean_display_title(&doc.title).to_owned())
                .unwrap_or_else(|| woffices_ui::clean_display_title(&tab.title()).to_owned());
            (title, path_str)
        })
        .collect();

    let mut cache = Vec::new();
    super::screens::fill_open_tab_entries(&mut cache, &tabs, &docs, &index_by_path);
    assert_eq!(cache, legacy);
    let ptr_before = cache.as_ptr();
    let cached_key = Some((1_u64, tabs.version()));

    // Simula un hit de caché sin cambios en catálogo ni pestañas.
    if cached_key != Some((1_u64, tabs.version())) {
        super::screens::fill_open_tab_entries(&mut cache, &tabs, &docs, &index_by_path);
    }
    assert_eq!(cache.as_ptr(), ptr_before);

    // Renombrar un documento + reordenar pestañas debe reflejarse al invalidar.
    docs[0].title = "Título Renombrado.pdf".to_owned();
    assert!(tabs.move_tab(0, 1));
    assert_ne!(cached_key, Some((1_u64, tabs.version())));
    super::screens::fill_open_tab_entries(&mut cache, &tabs, &docs, &index_by_path);
    assert_eq!(cache[1].0, "Título Renombrado");
}

#[test]
fn tab_entries_cache_outperforms_linear_scan_on_5k_docs() {
    let docs: Vec<LibraryDocument> = (0..5_000).map(synth_library_doc).collect();
    let index_by_path = super::library_actions::build_doc_index_by_path(&docs);
    let mut tabs = crate::tabs::Tabs::default();
    for i in (0..15).map(|k| k * 330) {
        tabs.push(crate::tabs::Tab::new(PathBuf::from(docs[i].path.clone())));
    }

    // Ruta antigua: búsqueda lineal O(tabs × docs) + asignaciones en cada frame.
    let t_legacy = std::time::Instant::now();
    let mut legacy_len = 0_usize;
    for _ in 0..60 {
        let entries: Vec<(String, String)> = tabs
            .items()
            .iter()
            .map(|tab| {
                let path_str = tab.path.display().to_string();
                let title = docs
                    .iter()
                    .find(|doc| doc.path.eq_ignore_ascii_case(&path_str))
                    .map(|doc| woffices_ui::clean_display_title(&doc.title).to_owned())
                    .unwrap_or_else(|| woffices_ui::clean_display_title(&tab.title()).to_owned());
                (title, path_str)
            })
            .collect();
        legacy_len += entries.len();
    }
    let legacy_us = t_legacy.elapsed().as_micros();

    // Ruta nueva: 1 reconstrucción O(tabs) + 60 lecturas desde el caché.
    let t_cached = std::time::Instant::now();
    let mut cache = Vec::new();
    let mut cached_key: Option<(u64, u64)> = None;
    let mut cached_len = 0_usize;
    for _ in 0..60 {
        let key = (1_u64, tabs.version());
        if cached_key != Some(key) {
            super::screens::fill_open_tab_entries(&mut cache, &tabs, &docs, &index_by_path);
            cached_key = Some(key);
        }
        cached_len += std::hint::black_box(&cache).len();
    }
    let cached_us = t_cached.elapsed().as_micros();

    assert_eq!(cached_len, legacy_len);
    println!(
        "[perf] tab_entries (5k docs × 15 tabs × 60 frames): legacy={} µs, cached={} µs (speedup {:.1}x)",
        legacy_us,
        cached_us,
        legacy_us as f64 / cached_us.max(1) as f64
    );
    assert!(
        cached_us * 5 < legacy_us,
        "se esperaba >=5x mejora: legacy={legacy_us} µs, cached={cached_us} µs"
    );
}

#[test]
fn refresh_visible_indices_matches_and_outperforms_doc_cloning_on_5k_docs() {
    let records: Vec<DocumentRecord> = (0..5_000_usize)
        .map(|i| {
            let mut rec = DocumentRecord::new_pending(
                DocumentId::new(format!("doc-{i:05}")),
                PathBuf::from(format!(r"C:\docs\carpeta\libro_{i}.pdf")),
                format!("hash-{i:05}"),
                4096 + i as u64,
                i as i64,
                format!("2026-01-{:02}T00:00:00Z", (i % 28) + 1),
            );
            rec.title = format!("Título de libro {}.pdf", i % 1200);
            rec.author = Some("Autor".to_owned());
            rec.page_count = 100 + (i % 50) as u32;
            rec.status = woffices_core::DocumentStatus::Ready;
            rec.favorite = i % 3 == 0;
            rec.tags = vec![format!("tag-{}", i % 8), "común".to_owned()];
            rec
        })
        .collect();
    let all_docs: Vec<LibraryDocument> = records
        .iter()
        .map(|rec| super::library_helpers::to_library_document(rec, Some(2)))
        .collect();
    let index_by_id = super::library_actions::build_doc_index_by_id(&all_docs);
    let query = DocumentFilter::new();

    // Ruta antigua: clona Vec<LibraryDocument> completo en cada cambio de filtro.
    let mut legacy_ids = Vec::new();
    let mut legacy_dups = rustc_hash::FxHashSet::default();
    let mut legacy_apply_us = 0_u128;
    let mut legacy_clone_us = 0_u128;
    let mut legacy_dup_us = 0_u128;
    let t_legacy = std::time::Instant::now();
    for _ in 0..10 {
        let t0 = std::time::Instant::now();
        let refs = query.apply_refs(&records);
        legacy_apply_us += t0.elapsed().as_micros();
        let t1 = std::time::Instant::now();
        let visible: Vec<LibraryDocument> = refs
            .into_iter()
            .map(|rec| super::library_helpers::to_library_document(rec, Some(2)))
            .collect();
        legacy_clone_us += t1.elapsed().as_micros();
        let t2 = std::time::Instant::now();
        legacy_dups = woffices_ui::compute_duplicate_title_ids(&visible);
        legacy_dup_us += t2.elapsed().as_micros();
        legacy_ids = std::hint::black_box(&visible)
            .iter()
            .map(|d| d.id.clone())
            .collect();
    }
    let legacy_us = t_legacy.elapsed().as_micros();

    // Ruta nueva: reutiliza Vec<usize> y lee all_documents por índice sin clonar.
    let mut visible_indices = Vec::new();
    let mut fast_dups = rustc_hash::FxHashSet::default();
    let mut fast_filter_us = 0_u128;
    let mut fast_dup_us = 0_u128;
    let t_fast = std::time::Instant::now();
    for _ in 0..10 {
        let t0 = std::time::Instant::now();
        super::library_actions::filter_visible_indices(
            &records,
            &query,
            None,
            &index_by_id,
            &mut visible_indices,
        );
        fast_filter_us += t0.elapsed().as_micros();
        let t1 = std::time::Instant::now();
        fast_dups = woffices_ui::compute_duplicate_title_ids_indexed(&all_docs, &visible_indices);
        fast_dup_us += t1.elapsed().as_micros();
        std::hint::black_box(&visible_indices);
    }
    let fast_us = t_fast.elapsed().as_micros();
    let fast_ids: Vec<String> = visible_indices
        .iter()
        .map(|&idx| all_docs[idx].id.clone())
        .collect();

    assert_eq!(fast_ids, legacy_ids);
    assert_eq!(fast_dups, legacy_dups);
    println!(
        "[perf] refresh_visible_indices (5k docs × 10 passes): legacy={} µs (apply={}, clone={}, dup={}), indexed={} µs (filter={}, dup={}) (speedup {:.2}x)",
        legacy_us,
        legacy_apply_us,
        legacy_clone_us,
        legacy_dup_us,
        fast_us,
        fast_filter_us,
        fast_dup_us,
        legacy_us as f64 / fast_us.max(1) as f64
    );
    let legacy_copy_us = legacy_clone_us + legacy_dup_us;
    let fast_copy_us = fast_filter_us.saturating_sub(legacy_apply_us) + fast_dup_us;
    assert!(
        fast_us < legacy_us,
        "se esperaba mejora total: legacy={legacy_us} µs, indexed={fast_us} µs (copy={legacy_copy_us} vs {fast_copy_us})"
    );
}
