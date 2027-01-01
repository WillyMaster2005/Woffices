use super::*;

/// Documento de prueba con una ruta de Windows.
fn sample_document() -> LibraryDocument {
    LibraryDocument {
        id: "doc-1".to_owned(),
        title: "Presupuesto".to_owned(),
        author: None,
        path: r"C:\docs\presupuesto.pdf".to_owned(),
        page_count: 3,
        size_bytes: 1024,
        status: DocumentStatus::Ready,
        favorite: false,
        last_opened_at: None,
        added_at: "2026-12-01T10:00:00Z".to_owned(),
        tags: vec!["Impuestos".to_owned()],
        reading_page: None,
        scanned: false,
        failure: None,
        read: false,
        content_hash: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef".to_owned(),
        text_source: TextSource::Native,
        ocr_engine: None,
        ocr_lang: None,
        text_chars: 0,
    }
}

#[test]
fn every_sort_order_has_a_label() {
    for sort in [
        SortKey::RecentActivity,
        SortKey::Title,
        SortKey::PageCount,
        SortKey::Size,
        SortKey::AddedAt,
    ] {
        assert!(!sort_label(sort).is_empty());
    }
}

#[test]
fn compact_density_tightens_grid_and_list_metrics() {
    let (comf_pad, comf_gap, comf_min, comf_text) = grid_metrics(false);
    let (comp_pad, comp_gap, comp_min, comp_text) = grid_metrics(true);
    assert!(comp_pad < comf_pad);
    assert!(comp_gap < comf_gap);
    assert!(comp_min < comf_min);
    assert!(comp_text <= comf_text);

    let (comf_h, comf_row_gap, comf_tw, comf_th) = list_metrics(false);
    let (comp_h, comp_row_gap, comp_tw, comp_th) = list_metrics(true);
    assert!(comp_h < comf_h);
    assert!(comp_row_gap < comf_row_gap);
    assert!(comp_tw < comf_tw && comp_th < comf_th);
}

/// Dibuja sin ventana y devuelve los textos que quedan dentro del recorte.
fn drawn_texts(draw: impl FnMut(&egui::Context)) -> Vec<String> {
    drawn_texts_sized(Vec2::new(1200.0, 800.0), draw)
}

/// Igual que [`drawn_texts`], con un tamaño de ventana concreto.
fn drawn_texts_sized(size: Vec2, mut draw: impl FnMut(&egui::Context)) -> Vec<String> {
    let ctx = egui::Context::default();
    Theme::apply(&ctx);
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(egui::pos2(0.0, 0.0), size)),
        ..egui::RawInput::default()
    };
    let output = ctx.run(input, &mut draw);

    output
        .shapes
        .into_iter()
        .filter_map(|clipped| match &clipped.shape {
            egui::Shape::Text(text)
                if clipped.clip_rect.intersects(text.visual_bounding_rect()) =>
            {
                Some(text.galley.job.text.clone())
            }
            _ => None,
        })
        .collect()
}

#[test]
fn the_header_offers_both_view_modes() {
    let mut view = LibraryView::default();
    let documents = [sample_document()];
    let texts = drawn_texts(|ctx| {
        egui::CentralPanel::default()
            .frame(egui::Frame::none().inner_margin(egui::Margin::same(24.0)))
            .show(ctx, |ui| {
                let mut action = None;
                render_header(
                    ui,
                    &mut view,
                    DocSlice::all(&documents),
                    &[],
                    None,
                    &mut action,
                );
            });
    });

    assert!(
        texts.iter().any(|text| text == "Lista"),
        "faltó «Lista»: {texts:?}"
    );
    assert!(
        texts.iter().any(|text| text == "Cuadrícula"),
        "faltó «Cuadrícula»: {texts:?}"
    );
}

#[test]
fn the_header_controls_keep_order_and_compact_width() {
    let mut view = LibraryView::default();
    let documents = [sample_document()];
    let size = Vec2::new(1200.0, 800.0);
    let ctx = egui::Context::default();
    Theme::apply(&ctx);
    let input = || egui::RawInput {
        screen_rect: Some(Rect::from_min_size(egui::pos2(0.0, 0.0), size)),
        ..egui::RawInput::default()
    };
    let mut draw = |ctx: &egui::Context| {
        egui::CentralPanel::default()
            .frame(egui::Frame::none().inner_margin(egui::Margin::same(24.0)))
            .show(ctx, |ui| {
                let mut action = None;
                render_header(
                    ui,
                    &mut view,
                    DocSlice::all(&documents),
                    &[],
                    None,
                    &mut action,
                );
            });
    };
    let _ = ctx.run(input(), &mut draw);
    let output = ctx.run(input(), &mut draw);

    let rect_of = |label: &str| {
        output
            .shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) if text.galley.job.text == label => {
                    Some(text.visual_bounding_rect())
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("no se dibujó «{label}»"))
    };

    let title_rect = rect_of("Biblioteca");
    let sort_rect = rect_of("Más recientes");
    let grid_rect = rect_of("Cuadrícula");
    let list_rect = rect_of("Lista");

    assert!(
        title_rect.right() < sort_rect.left(),
        "el título y el orden se solapan o invierten: {title_rect:?} vs {sort_rect:?}"
    );
    assert!(
        sort_rect.right() < grid_rect.left(),
        "el orden y «Cuadrícula» se solapan o invierten: {sort_rect:?} vs {grid_rect:?}"
    );
    assert!(
        grid_rect.right() < list_rect.left(),
        "«Cuadrícula» y «Lista» se solapan o invierten: {grid_rect:?} vs {list_rect:?}"
    );
    assert!(
        list_rect.right() <= size.x,
        "el selector se sale de la ventana: {list_rect:?}"
    );
    assert!(
        (list_rect.right() - grid_rect.left()) < 220.0,
        "el selector segmentado se estiró demasiado: grid={grid_rect:?}, list={list_rect:?}"
    );
    assert!(
        title_rect.bottom() < 120.0 && grid_rect.bottom() < 120.0,
        "la cabecera creció verticalmente: title={title_rect:?}, grid={grid_rect:?}"
    );
}

#[test]
fn the_list_view_shows_the_document_path() {
    let mut view = LibraryView {
        mode: LibraryMode::List,
        ..LibraryView::default()
    };
    let documents = [sample_document()];
    let counts = LibraryCounts {
        all: 1,
        unread: 1,
        ..LibraryCounts::default()
    };
    let texts = drawn_texts(|ctx| {
        let _ = render_library(
            ctx,
            &mut view,
            &documents,
            &counts,
            false,
            &rustc_hash::FxHashMap::default(),
            None,
        );
    });

    assert!(
        texts.iter().any(|text| text == r"C:\docs\presupuesto.pdf"),
        "la fila no muestra la ruta: {texts:?}"
    );
}

#[test]
fn the_details_panel_shows_the_selected_document() {
    let mut view = LibraryView {
        selection: vec!["doc-1".to_owned()],
        ..LibraryView::default()
    };
    let documents = [sample_document()];
    let counts = LibraryCounts {
        all: 1,
        unread: 1,
        ..LibraryCounts::default()
    };
    // Ventana alta: las etiquetas van tras las acciones y en una ventana
    // baja se alcanzan con el scroll.
    let texts = drawn_texts_sized(Vec2::new(1200.0, 1080.0), |ctx| {
        let _ = render_library(
            ctx,
            &mut view,
            &documents,
            &counts,
            false,
            &rustc_hash::FxHashMap::default(),
            None,
        );
    });

    // Los botones llevan el icono del juego Phosphor en columna delante del texto.
    for expected in [
        "Detalles",
        "Presupuesto",
        "Sin autor",
        r"C:\docs\presupuesto.pdf",
        "PÁGINAS",
        "TAMAÑO",
        "Etiquetas",
        "Impuestos  ×",
        "Añadir etiqueta…",
    ] {
        assert!(
            texts.iter().any(|text| text == expected),
            "faltó «{expected}»: {texts:?}"
        );
    }
    for (icon, label) in [
        (icons::FILE_PDF, "Abrir documento"),
        (icons::CLIPBOARD, "Copiar ruta"),
        (icons::FOLDER_OPEN, "Mostrar en el Explorador"),
        (icons::PRINTER, "Imprimir…"),
        (icons::STAR, "Añadir a favoritos"),
    ] {
        assert!(
            texts.windows(2).any(|w| w[0] == icon && w[1] == label),
            "faltó ({icon}, «{label}»): {texts:?}"
        );
    }
}

#[test]
fn the_topbar_offers_the_settings_screen() {
    let mut view = LibraryView::default();
    let documents: [LibraryDocument; 0] = [];
    let counts = LibraryCounts::default();
    let texts = drawn_texts(|ctx| {
        let _ = render_library(
            ctx,
            &mut view,
            &documents,
            &counts,
            false,
            &rustc_hash::FxHashMap::default(),
            None,
        );
    });

    assert!(
        texts.iter().any(|text| text.contains(icons::GEAR)),
        "faltó el botón de ajustes: {texts:?}"
    );
}

/// Anchos de referencia del arreglo de la barra superior: uno ancho y otro
/// estrecho. Ninguno debe empujar botones fuera de la ventana.
#[test]
fn the_topbar_fits_wide_and_narrow_windows() {
    for (size, full_labels) in [
        (Vec2::new(1400.0, 900.0), true),
        (Vec2::new(1060.0, 800.0), true),
        (Vec2::new(560.0, 700.0), false),
    ] {
        let mut view = LibraryView::default();
        let documents: [LibraryDocument; 0] = [];
        let counts = LibraryCounts::default();
        let ctx = egui::Context::default();
        Theme::apply(&ctx);
        let input = || egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::pos2(0.0, 0.0), size)),
            ..egui::RawInput::default()
        };
        let mut draw = |ctx: &egui::Context| {
            let _ = render_library(
                ctx,
                &mut view,
                &documents,
                &counts,
                false,
                &rustc_hash::FxHashMap::default(),
                None,
            );
        };
        // Dos pasadas: la primera fija el tamaño de los widgets.
        let _ = ctx.run(input(), &mut draw);
        let output = ctx.run(input(), &mut draw);

        let search_label = "Filtrar o buscar en contenido…";
        // Solo la barra superior: la pantalla vacía repite el texto de importar.
        let topbar_texts: Vec<&str> = output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) if text.visual_bounding_rect().min.y < 80.0 => {
                    Some(text.galley.job.text.as_str())
                }
                _ => None,
            })
            .collect();
        assert!(
            topbar_texts.contains(&search_label),
            "faltó el buscador a {size:?}: {topbar_texts:?}"
        );
        let import_label = format!("{}  Importar carpeta", icons::FOLDER_PLUS);
        assert_eq!(
            topbar_texts.contains(&import_label.as_str()),
            full_labels,
            "el botón de importar no cambió de forma a {size:?}: {topbar_texts:?}"
        );

        let right = output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) if text.visual_bounding_rect().min.y < 80.0 => {
                    Some(text.visual_bounding_rect().right())
                }
                _ => None,
            })
            .fold(0.0_f32, f32::max);
        assert!(
            right <= size.x,
            "la barra superior se sale de la ventana a {size:?}: {right} > {}",
            size.x
        );
    }
}

#[test]
fn the_details_panel_says_where_to_continue() {
    let mut view = LibraryView {
        selection: vec!["doc-1".to_owned()],
        ..LibraryView::default()
    };
    // La página guardada supera el total: se muestra el total, no un
    // número imposible.
    let mut document = sample_document();
    document.reading_page = Some(12);
    let documents = [document];
    let counts = LibraryCounts {
        all: 1,
        unread: 1,
        ..LibraryCounts::default()
    };
    let texts = drawn_texts_sized(Vec2::new(1200.0, 1000.0), |ctx| {
        let _ = render_library(
            ctx,
            &mut view,
            &documents,
            &counts,
            false,
            &rustc_hash::FxHashMap::default(),
            None,
        );
    });

    assert!(
        texts.iter().any(|text| text == "Continuar en pág. 3"),
        "faltó la página de continuación: {texts:?}"
    );
}

#[test]
fn empty_filter_with_query_offers_deep_search() {
    let mut view = LibraryView {
        search: "cláusula".to_owned(),
        ..LibraryView::default()
    };
    let documents: [LibraryDocument; 0] = [];
    let counts = LibraryCounts {
        all: 5,
        ..LibraryCounts::default()
    };
    let texts = drawn_texts_sized(Vec2::new(1200.0, 800.0), |ctx| {
        let _ = render_library(
            ctx,
            &mut view,
            &documents,
            &counts,
            false,
            &rustc_hash::FxHashMap::default(),
            None,
        );
    });

    for expected in [
        "Sin coincidencias en título o autor".to_owned(),
        format!(
            "{}  Buscar «cláusula» en contenido",
            icons::MAGNIFYING_GLASS
        ),
        format!(
            "{} {}",
            tr("En contenido", "In content"),
            icons::ARROW_RIGHT
        ),
        "Limpiar filtro".to_owned(),
    ] {
        assert!(
            texts.iter().any(|text| text == &expected),
            "faltó «{expected}»: {texts:?}"
        );
    }
}

#[test]
fn failed_document_details_show_reason_and_retry() {
    let mut view = LibraryView {
        selection: vec!["doc-1".to_owned()],
        ..LibraryView::default()
    };
    let mut document = sample_document();
    document.status = DocumentStatus::Failed;
    document.failure = Some("Archivo PDF dañado".to_owned());
    let documents = [document];
    let counts = LibraryCounts {
        all: 1,
        failed: 1,
        ..LibraryCounts::default()
    };
    let texts = drawn_texts_sized(Vec2::new(1200.0, 1000.0), |ctx| {
        let _ = render_library(
            ctx,
            &mut view,
            &documents,
            &counts,
            false,
            &rustc_hash::FxHashMap::default(),
            None,
        );
    });

    assert!(
        texts.iter().any(|text| text == "Archivo PDF dañado"),
        "faltó «Archivo PDF dañado»: {texts:?}"
    );
    for (icon, label) in [
        (icons::ARROW_SQUARE_OUT, "Abrir con otra app…"),
        (icons::PENCIL_SIMPLE, "Editar título y autor"),
        (icons::ARROWS_CLOCKWISE, "Reintentar análisis"),
    ] {
        assert!(
            texts.windows(2).any(|w| w[0] == icon && w[1] == label),
            "faltó ({icon}, «{label}»): {texts:?}"
        );
    }
}

#[test]
fn missing_document_details_and_header_offer_removal() {
    let mut view = LibraryView {
        status: Some(DocumentStatus::Missing),
        selection: vec!["doc-1".to_owned()],
        ..LibraryView::default()
    };
    let mut document = sample_document();
    document.status = DocumentStatus::Missing;
    let documents = [document];
    let counts = LibraryCounts {
        all: 1,
        missing: 1,
        ..LibraryCounts::default()
    };
    let texts = drawn_texts_sized(Vec2::new(1200.0, 1000.0), |ctx| {
        let _ = render_library(
            ctx,
            &mut view,
            &documents,
            &counts,
            false,
            &rustc_hash::FxHashMap::default(),
            None,
        );
    });

    let header_remove = format!("{} Quitar faltantes (1)", icons::TRASH);
    assert!(
        texts.iter().any(|text| text == &header_remove),
        "faltó «{header_remove}»: {texts:?}"
    );
    for (icon, label) in [
        (icons::FOLDER_OPEN, "Reubicar archivo…"),
        (icons::TRASH, "Quitar de la biblioteca"),
    ] {
        assert!(
            texts.windows(2).any(|w| w[0] == icon && w[1] == label),
            "faltó ({icon}, «{label}»): {texts:?}"
        );
    }
}

/// El enlace de continuar informa y además abre el documento.
#[test]
fn the_continue_link_opens_the_document() {
    let mut view = LibraryView {
        selection: vec!["doc-1".to_owned()],
        ..LibraryView::default()
    };
    let mut document = sample_document();
    document.reading_page = Some(3);
    let documents = [document];
    let counts = LibraryCounts {
        all: 1,
        unread: 1,
        ..LibraryCounts::default()
    };

    let size = Vec2::new(1200.0, 1000.0);
    let ctx = egui::Context::default();
    Theme::apply(&ctx);
    let input = |events: Vec<egui::Event>| egui::RawInput {
        screen_rect: Some(Rect::from_min_size(egui::pos2(0.0, 0.0), size)),
        events,
        ..egui::RawInput::default()
    };
    let empty = || rustc_hash::FxHashMap::default();

    // Primera pasada: dibujar y localizar el texto del enlace.
    let mut draw = |ctx: &egui::Context| {
        let _ = render_library(ctx, &mut view, &documents, &counts, false, &empty(), None);
    };
    let _ = ctx.run(input(Vec::new()), &mut draw);
    let output = ctx.run(input(Vec::new()), &mut draw);
    let center = output
        .shapes
        .iter()
        .find_map(|clipped| match &clipped.shape {
            egui::Shape::Text(text) if text.galley.job.text == "Continuar en pág. 3" => {
                Some(text.visual_bounding_rect().center())
            }
            _ => None,
        });
    let Some(center) = center else {
        panic!("no se dibujó el enlace de continuar")
    };

    // Pulsar sobre el enlace y soltar en el frame siguiente.
    let press = egui::Event::PointerButton {
        pos: center,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::default(),
    };
    let release = egui::Event::PointerButton {
        pos: center,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::default(),
    };
    let _ = ctx.run(
        input(vec![egui::Event::PointerMoved(center), press]),
        &mut draw,
    );

    let mut action = None;
    let mut click = |ctx: &egui::Context| {
        action = render_library(ctx, &mut view, &documents, &counts, false, &empty(), None);
    };
    let _ = ctx.run(input(vec![release]), &mut click);

    assert!(
        matches!(&action, Some(LibraryAction::Open(id)) if id == "doc-1"),
        "el enlace no abrió el documento"
    );
}

#[test]
fn closing_the_details_panel_clears_the_selection() {
    let mut view = LibraryView {
        selection: vec!["doc-1".to_owned()],
        ..LibraryView::default()
    };
    // Sin el documento en la lista, el panel se cierra solo.
    let mut action = None;
    let ctx = egui::Context::default();
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        render_details(
            ctx,
            &mut view,
            DocSlice::all(&[]),
            &[],
            &[],
            &rustc_hash::FxHashMap::default(),
            &mut action,
        );
    });
    assert!(view.selection.is_empty());
}

#[test]
fn tint_is_stable_and_within_palette() {
    let a = tint_for("doc-abc");
    let b = tint_for("doc-abc");
    assert_eq!(a.paper, b.paper);
    assert_eq!(a.spine, b.spine);
    assert!(TINTS.iter().any(|t| t.paper == a.paper));
}

#[test]
fn formats_bytes_with_spanish_decimal() {
    assert_eq!(format_bytes(512), "512 B");
    assert_eq!(format_bytes(1024 * 1024), "1,0 MB");
}

#[test]
fn cover_tints_keep_readable_ink_contrast() {
    for tint in TINTS {
        let ratio = crate::theme::contrast_ratio(tint.spine, tint.paper);
        assert!(ratio >= 4.5, "tinte con contraste {ratio:.2}:1");
    }
}

#[test]
fn sidebar_shows_saved_searches_when_present() {
    let mut view = LibraryView {
        saved_searches: vec!["arquitectura hexagonal".to_owned()],
        ..LibraryView::default()
    };
    let counts = LibraryCounts::default();
    let ctx = egui::Context::default();
    Theme::apply(&ctx);
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(
            egui::pos2(0.0, 0.0),
            Vec2::new(1200.0, 800.0),
        )),
        ..egui::RawInput::default()
    };
    let mut action = None;
    let output = ctx.run(input, |ctx| {
        render_sidebar(ctx, &mut view, &counts, &mut action);
    });
    let texts: Vec<&str> = output
        .shapes
        .iter()
        .filter_map(|c| match &c.shape {
            egui::Shape::Text(t) => Some(t.galley.job.text.as_str()),
            _ => None,
        })
        .collect();
    assert!(texts.contains(&"Guardadas"), "faltó Guardadas: {texts:?}");
    assert!(
        texts.iter().any(|t| t.contains("arquitectura")),
        "faltó la búsqueda guardada: {texts:?}"
    );
}

#[test]
fn details_panel_shows_read_pill_and_toggle_label() {
    let mut unread = sample_document();
    unread.read = false;
    let mut read = sample_document();
    read.read = true;

    let render_texts = |doc: LibraryDocument| {
        let mut view = LibraryView {
            selection: vec![doc.id.clone()],
            ..LibraryView::default()
        };
        let ctx = egui::Context::default();
        Theme::apply(&ctx);
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                Vec2::new(1200.0, 900.0),
            )),
            ..egui::RawInput::default()
        };
        let mut action = None;
        let docs = [doc];
        let output = ctx.run(input, |ctx| {
            render_details(
                ctx,
                &mut view,
                DocSlice::all(&docs),
                &[],
                &[],
                &rustc_hash::FxHashMap::default(),
                &mut action,
            );
        });
        output
            .shapes
            .into_iter()
            .filter_map(|c| match c.shape {
                egui::Shape::Text(t) => Some(t.galley.job.text.clone()),
                _ => None,
            })
            .collect::<Vec<_>>()
    };

    let unread_texts = render_texts(unread);
    assert!(
        unread_texts.iter().any(|t| t.contains("Marcar como leído")),
        "faltó botón Marcar como leído: {unread_texts:?}"
    );
    assert!(!unread_texts.iter().any(|t| t.trim() == "Leído"));

    let read_texts = render_texts(read);
    assert!(
        read_texts
            .iter()
            .any(|t| t.contains("Leído") && !t.contains("no leído")),
        "faltó pastilla Leído: {read_texts:?}"
    );
    assert!(
        read_texts
            .iter()
            .any(|t| t.contains("Marcar como no leído")),
        "faltó botón Marcar como no leído: {read_texts:?}"
    );
}

#[test]
fn status_bar_shows_paused_ingest_resume_pill() {
    let view = LibraryView {
        ingest_paused: true,
        ..LibraryView::default()
    };
    let counts = LibraryCounts::default();
    let ctx = egui::Context::default();
    Theme::apply(&ctx);
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(
            egui::pos2(0.0, 0.0),
            Vec2::new(1200.0, 800.0),
        )),
        ..egui::RawInput::default()
    };
    let mut action = None;
    let output = ctx.run(input, |ctx| {
        render_status_bar(ctx, &view, &counts, 0, false, &mut action);
    });
    let texts: Vec<&str> = output
        .shapes
        .iter()
        .filter_map(|c| match &c.shape {
            egui::Shape::Text(t) => Some(t.galley.job.text.as_str()),
            _ => None,
        })
        .collect();
    assert!(
        texts.iter().any(|t| t.contains("Ingesta en pausa")),
        "faltó pastilla Ingesta en pausa: {texts:?}"
    );
}

#[test]
fn status_bar_and_sidebar_render_in_english() {
    crate::i18n::set_locale(crate::i18n::Locale::En);
    let mut view = LibraryView {
        ingest_paused: true,
        ..LibraryView::default()
    };
    let counts = LibraryCounts {
        folders: vec![FolderNode {
            path: r"C:\Docs".to_owned(),
            label: "Docs".to_owned(),
            depth: 0,
            has_children: false,
            is_root: true,
            count: 4,
            parent_path: None,
        }],
        ..LibraryCounts::default()
    };
    let ctx = egui::Context::default();
    Theme::apply(&ctx);
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(
            egui::pos2(0.0, 0.0),
            Vec2::new(1200.0, 800.0),
        )),
        ..egui::RawInput::default()
    };
    let mut action = None;
    let output = ctx.run(input, |ctx| {
        render_sidebar(ctx, &mut view, &counts, &mut action);
        render_status_bar(ctx, &view, &counts, 0, false, &mut action);
    });
    crate::i18n::set_locale(crate::i18n::Locale::Es);

    let texts: Vec<&str> = output
        .shapes
        .iter()
        .filter_map(|c| match &c.shape {
            egui::Shape::Text(t) => Some(t.galley.job.text.as_str()),
            _ => None,
        })
        .collect();
    for expected in [
        "Folders",
        "Lists",
        "Tags",
        "All",
        "Unread",
        "Commands",
        "Shortcuts",
    ] {
        assert!(
            texts.contains(&expected),
            "faltó «{expected}» en inglés: {texts:?}"
        );
    }
    assert!(
        !texts.contains(&"LIBRARY")
            && !texts.contains(&"STATUS")
            && !texts.contains(&"Local-first · no telemetry"),
        "quedaron cabeceras o pie redundantes en el sidebar: {texts:?}"
    );
    assert!(
        texts.iter().any(|t| t.contains("Ingestion paused")),
        "faltó Ingestion paused en inglés: {texts:?}"
    );
}

#[test]
fn sidebar_renders_folder_tree_and_breadcrumbs() {
    let root = r"C:\Users\Ana\Documents".to_owned();
    let child = r"C:\Users\Ana\Documents\Universidad\Redes".to_owned();
    let folders = vec![
        FolderNode {
            path: root.clone(),
            label: "Documents".to_owned(),
            depth: 0,
            has_children: true,
            is_root: true,
            count: 5,
            parent_path: None,
        },
        FolderNode {
            path: child.clone(),
            label: "Universidad / Redes".to_owned(),
            depth: 1,
            has_children: false,
            is_root: false,
            count: 3,
            parent_path: Some(root.clone()),
        },
    ];
    let mut view = LibraryView {
        folder: Some(child),
        folders_initialized: true,
        expanded_folders: std::collections::HashSet::from([woffices_core::normalize_folder_key(
            &root,
        )]),
        ..LibraryView::default()
    };
    let counts = LibraryCounts {
        folders: folders.clone(),
        ..LibraryCounts::default()
    };
    let ctx = egui::Context::default();
    Theme::apply(&ctx);
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(
            egui::pos2(0.0, 0.0),
            Vec2::new(1200.0, 800.0),
        )),
        ..egui::RawInput::default()
    };
    let mut action = None;
    let output = ctx.run(input, |ctx| {
        render_sidebar(ctx, &mut view, &counts, &mut action);
        egui::CentralPanel::default().show(ctx, |ui| {
            render_header(
                ui,
                &mut view,
                DocSlice::all(&[]),
                &folders,
                None,
                &mut action,
            );
        });
    });

    let texts: Vec<&str> = output
        .shapes
        .iter()
        .filter_map(|c| match &c.shape {
            egui::Shape::Text(t) => Some(t.galley.job.text.as_str()),
            _ => None,
        })
        .collect();
    for expected in ["Carpetas", "Documents", "Universidad / Redes", "Biblioteca"] {
        assert!(
            texts.contains(&expected),
            "faltó «{expected}» en árbol/migas: {texts:?}"
        );
    }

    // Contraer la raíz oculta la carpeta hija.
    view.expanded_folders.clear();
    let output_collapsed = ctx.run(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                Vec2::new(1200.0, 800.0),
            )),
            ..egui::RawInput::default()
        },
        |ctx| {
            render_sidebar(ctx, &mut view, &counts, &mut action);
        },
    );
    let collapsed_texts: Vec<&str> = output_collapsed
        .shapes
        .iter()
        .filter_map(|c| match &c.shape {
            egui::Shape::Text(t) => Some(t.galley.job.text.as_str()),
            _ => None,
        })
        .collect();
    assert!(collapsed_texts.contains(&"Documents"));
    assert!(!collapsed_texts.contains(&"Universidad / Redes"));
}

#[test]
fn bulk_details_renders_batch_actions_and_tag_controls() {
    let mut doc1 = sample_document();
    doc1.id = "doc-1".to_owned();
    doc1.title = "Primero".to_owned();
    let mut doc2 = sample_document();
    doc2.id = "doc-2".to_owned();
    doc2.title = "Segundo".to_owned();
    doc2.tags = vec!["Archivo".to_owned()];

    let mut view = LibraryView {
        selection: vec!["doc-1".to_owned(), "doc-2".to_owned()],
        ..LibraryView::default()
    };
    let docs = [doc1, doc2];
    let available_tags = [
        ("Impuestos".to_owned(), 1),
        ("Archivo".to_owned(), 1),
        ("Urgente".to_owned(), 2),
    ];
    let ctx = egui::Context::default();
    Theme::apply(&ctx);
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(
            egui::pos2(0.0, 0.0),
            Vec2::new(1200.0, 900.0),
        )),
        ..egui::RawInput::default()
    };
    let mut action = None;
    let output = ctx.run(input, |ctx| {
        render_bulk_details(
            ctx,
            &mut view,
            DocSlice::all(&docs),
            &available_tags,
            &[],
            &mut action,
        );
    });
    let texts: Vec<&str> = output
        .shapes
        .iter()
        .filter_map(|c| match &c.shape {
            egui::Shape::Text(t) => Some(t.galley.job.text.as_str()),
            _ => None,
        })
        .collect();
    for expected in [
        "Acciones en lote",
        "Etiquetas",
        "Impuestos  ×",
        "Archivo  ×",
        "+ Urgente",
    ] {
        assert!(
            texts.contains(&expected),
            "faltó «{expected}» en acciones en lote: {texts:?}"
        );
    }
    assert!(
        texts.iter().any(|t| t.contains("Marcar todos como leídos")),
        "faltó marcar todos como leídos: {texts:?}"
    );
    assert!(
        texts.iter().any(|t| t.contains("Añadir todos a favoritos")),
        "faltó añadir todos a favoritos: {texts:?}"
    );
}

#[test]
fn details_panel_shows_short_blake3_hash_and_copy_button() {
    let doc = sample_document();
    let mut view = LibraryView {
        selection: vec![doc.id.clone()],
        ..LibraryView::default()
    };
    let docs = [doc];
    let ctx = egui::Context::default();
    Theme::apply(&ctx);
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(
            egui::pos2(0.0, 0.0),
            Vec2::new(1200.0, 1000.0),
        )),
        ..egui::RawInput::default()
    };
    let mut action = None;
    let output = ctx.run(input, |ctx| {
        render_details(
            ctx,
            &mut view,
            DocSlice::all(&docs),
            &[],
            &[],
            &rustc_hash::FxHashMap::default(),
            &mut action,
        );
    });
    let texts: Vec<&str> = output
        .shapes
        .iter()
        .filter_map(|c| match &c.shape {
            egui::Shape::Text(t) => Some(t.galley.job.text.as_str()),
            _ => None,
        })
        .collect();
    assert!(
        texts.contains(&"HASH BLAKE3"),
        "faltó HASH BLAKE3: {texts:?}"
    );
    assert!(
        texts.contains(&"0123456789ab…89abcdef"),
        "faltó hash abreviado: {texts:?}"
    );
    assert!(
        texts.iter().any(|t| t.contains("Copiar hash")),
        "faltó Copiar hash: {texts:?}"
    );
}

#[test]
fn the_topbar_theme_menu_lists_all_ui_themes_and_emits_selection() {
    crate::i18n::set_locale(crate::i18n::Locale::Es);
    let mut view = LibraryView {
        ui_theme: UiThemePreference::WarmDark,
        ..LibraryView::default()
    };
    let documents: [LibraryDocument; 0] = [];
    let counts = LibraryCounts::default();
    let ctx = egui::Context::default();
    Theme::apply(&ctx);
    let size = Vec2::new(1280.0, 800.0);
    let popup_id = egui::Id::new("topbar_theme_menu");
    ctx.memory_mut(|mem| mem.open_popup(popup_id));

    let input = || egui::RawInput {
        screen_rect: Some(Rect::from_min_size(egui::pos2(0.0, 0.0), size)),
        ..egui::RawInput::default()
    };
    let mut draw = |ctx: &egui::Context| {
        let _ = render_library(
            ctx,
            &mut view,
            &documents,
            &counts,
            false,
            &rustc_hash::FxHashMap::default(),
            None,
        );
    };
    let _ = ctx.run(input(), &mut draw);
    let output = ctx.run(input(), &mut draw);

    let find_rect = |needle: &str| {
        output
            .shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) if text.galley.job.text == needle => {
                    Some(text.visual_bounding_rect())
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("faltó «{needle}» en el menú de tema"))
    };

    for label in [
        "Apariencia",
        "Sistema",
        "Obsidiana",
        "Noche cálida",
        "Papel claro",
    ] {
        let rect = find_rect(label);
        assert!(
            rect.right() <= size.x,
            "«{label}» se salió del borde derecho: {rect:?}"
        );
    }

    let target = find_rect("Papel claro").center();
    let mut click_action = None;
    let mut run_events = |events: Vec<egui::Event>| {
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::pos2(0.0, 0.0), size)),
            events,
            ..egui::RawInput::default()
        };
        let _ = ctx.run(raw, |ctx| {
            let act = render_library(
                ctx,
                &mut view,
                &documents,
                &counts,
                false,
                &rustc_hash::FxHashMap::default(),
                None,
            );
            if act.is_some() {
                click_action = act;
            }
        });
    };
    run_events(vec![egui::Event::PointerMoved(target)]);
    run_events(vec![egui::Event::PointerButton {
        pos: target,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    }]);
    run_events(vec![egui::Event::PointerButton {
        pos: target,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    }]);

    assert_eq!(
        click_action,
        Some(LibraryAction::SetUiTheme(UiThemePreference::Light))
    );
}

#[test]
fn reading_list_view_shows_progress_actions_and_manual_order_badges() {
    crate::i18n::set_locale(crate::i18n::Locale::Es);
    let mut doc1 = sample_document();
    doc1.id = "d1".to_owned();
    doc1.title = "Primero".to_owned();
    doc1.read = true;
    doc1.page_count = 10;
    let mut doc2 = sample_document();
    doc2.id = "d2".to_owned();
    doc2.title = "Segundo".to_owned();
    doc2.read = false;
    doc2.page_count = 25;
    let mut doc3 = sample_document();
    doc3.id = "d3".to_owned();
    doc3.title = "Tercero".to_owned();
    doc3.read = true;
    doc3.page_count = 15;
    let docs = [doc1, doc2, doc3];
    let counts = LibraryCounts {
        all: 3,
        reading_lists: vec![ReadingListSummary {
            id: "list-1".to_owned(),
            name: "Plan de estudio".to_owned(),
            total: 3,
            read_count: 2,
            pages_total: 50,
            pages_remaining: 25,
            document_ids: vec!["d1".to_owned(), "d2".to_owned(), "d3".to_owned()],
        }],
        ..LibraryCounts::default()
    };
    let mut view = LibraryView {
        reading_list: Some("list-1".to_owned()),
        mode: LibraryMode::List,
        ..LibraryView::default()
    };
    let ctx = egui::Context::default();
    Theme::apply(&ctx);
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(
            egui::pos2(0.0, 0.0),
            Vec2::new(1280.0, 820.0),
        )),
        ..egui::RawInput::default()
    };
    let thumbs = rustc_hash::FxHashMap::default();
    let out = ctx.run(input, |ctx| {
        let _ = render_library(ctx, &mut view, &docs, &counts, false, &thumbs, None);
    });
    let texts: Vec<&str> = out
        .shapes
        .iter()
        .filter_map(|c| match &c.shape {
            egui::Shape::Text(t) => Some(t.galley.job.text.as_str()),
            _ => None,
        })
        .collect();
    for expected in [
        "Listas",
        "Lista de lectura",
        "Plan de estudio",
        "Orden manual",
        "Continuar lista",
        "Abrir en pestañas",
        "Unir en PDF",
    ] {
        assert!(
            texts.iter().any(|t| t.contains(expected)),
            "faltó «{expected}» en la vista de lista de lectura: {texts:?}"
        );
    }
    assert!(
        texts
            .iter()
            .any(|t| t.contains("2 / 3 leídos") && t.contains("67 %")),
        "faltó el resumen de progreso en la cabecera: {texts:?}"
    );
    assert!(
        texts.contains(&"1") && texts.contains(&"2") && texts.contains(&"3"),
        "faltaron los índices de orden manual en las filas: {texts:?}"
    );
}

#[test]
fn narrow_hidpi_card_hover_tooltip_settles_without_loop() {
    let ppp = 1.5_f32;
    let size_pt = Vec2::new(640.0 / ppp, 640.0 / ppp);
    let docs: Vec<LibraryDocument> = (0..4)
        .map(|i| {
            let mut doc = sample_document();
            doc.id = format!("doc-{i}");
            doc.title = format!("Documento de prueba numero {i} con titulo largo");
            doc.path = format!(
                r"C:\Users\User\Downloads\Despertar para morir - Concha Espina (BDeBooks.com) {i}.pdf"
            );
            doc
        })
        .collect();
    let counts = LibraryCounts {
        all: docs.len(),
        folders: vec![FolderNode {
            path: r"C:\Users\User\Downloads".to_owned(),
            label: "Downloads".to_owned(),
            count: docs.len(),
            depth: 0,
            parent_path: None,
            is_root: true,
            has_children: false,
        }],
        ..LibraryCounts::default()
    };
    let thumbs = rustc_hash::FxHashMap::default();
    let mut saw_tooltip_text = false;

    for (x, y) in [(150.0_f32, 230.0_f32), (210.0, 230.0), (310.0, 230.0)] {
        let ctx = egui::Context::default();
        ctx.set_pixels_per_point(ppp);
        Theme::apply(&ctx);
        let mut view = LibraryView::default();
        for frame in 0..40 {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, size_pt)),
                time: Some(f64::from(frame) * 0.05),
                events: if frame == 0 {
                    vec![egui::Event::PointerMoved(egui::pos2(x, y))]
                } else {
                    vec![]
                },
                ..egui::RawInput::default()
            };
            let out = ctx.run(input, |ctx| {
                let _ = render_library(
                    ctx,
                    &mut view,
                    &docs,
                    &counts,
                    false,
                    &thumbs,
                    Some("Despertar para morir"),
                );
            });
            if out.shapes.iter().any(|clipped| match &clipped.shape {
                egui::Shape::Text(t) => t.galley.job.text.contains("Despertar para morir -"),
                _ => false,
            }) {
                saw_tooltip_text = true;
            }
            if frame == 39 {
                assert!(
                    !ctx.has_requested_repaint(),
                    "hover ({x},{y}) sigue pidiendo repintado: {:?}",
                    ctx.repaint_causes()
                );
                assert_eq!(
                    ctx.layer_id_at(egui::pos2(x, y)).map(|l| l.order),
                    Some(egui::Order::Background),
                    "el tooltip no debe interceptar el puntero en ({x},{y})"
                );
            }
        }
    }
    assert!(saw_tooltip_text, "el tooltip no llegó a mostrarse");
}

#[test]
fn fit_cover_rect_preserves_landscape_aspect_ratio() {
    let slot = Rect::from_min_size(egui::pos2(10.0, 20.0), Vec2::new(160.0, 208.0));

    let bottom = fit_cover_rect(slot, [240, 135], true);
    assert!((bottom.width() - 160.0).abs() < 0.01);
    assert!((bottom.height() - 90.0).abs() < 0.01);
    assert!((bottom.bottom() - slot.bottom()).abs() < 0.01);
    assert!((bottom.center().x - slot.center().x).abs() < 0.01);

    let centered = fit_cover_rect(slot, [240, 135], false);
    assert!((centered.width() - 160.0).abs() < 0.01);
    assert!((centered.height() - 90.0).abs() < 0.01);
    assert!((centered.center().y - slot.center().y).abs() < 0.01);
}

#[test]
fn fit_cover_rect_keeps_portrait_and_handles_zero_sizes() {
    let slot = Rect::from_min_size(egui::pos2(0.0, 0.0), Vec2::new(160.0, 208.0));
    let portrait = fit_cover_rect(slot, [240, 312], true);
    assert!((portrait.width() - 160.0).abs() < 0.01);
    assert!((portrait.height() - 208.0).abs() < 0.01);

    assert_eq!(fit_cover_rect(slot, [0, 135], true), slot);
    assert_eq!(fit_cover_rect(slot, [240, 0], false), slot);
}

#[test]
fn empty_favorites_shows_contextual_copy_instead_of_import() {
    crate::i18n::set_locale(crate::i18n::Locale::Es);
    let ctx = egui::Context::default();
    Theme::apply(&ctx);
    let mut view = LibraryView {
        filter: DocumentScope::Favorites,
        ..LibraryView::default()
    };
    let mut action = None;
    let output = ctx.run(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                Vec2::new(900.0, 600.0),
            )),
            ..egui::RawInput::default()
        },
        |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                render_empty_library(ui, &mut view, false, false, &mut action);
            });
        },
    );
    let texts: Vec<String> = output
        .shapes
        .into_iter()
        .filter_map(|c| match c.shape {
            egui::Shape::Text(t) => Some(t.galley.job.text.clone()),
            _ => None,
        })
        .collect();
    assert!(
        texts.iter().any(|t| t.contains("Aún no tienes favoritos")),
        "texts: {texts:?}"
    );
    assert!(
        texts.iter().any(|t| t.contains("Ver todos los documentos")),
        "texts: {texts:?}"
    );
    assert!(
        !texts.iter().any(|t| t.contains("Importar carpeta")),
        "texts: {texts:?}"
    );
}
