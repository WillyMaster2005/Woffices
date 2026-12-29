use super::*;

#[test]
fn draft_undo_redo() {
    let mut draft = EditDraft::new();
    draft.push(EditOperation::CoverRect {
        page: 0,
        rect: PdfRect::new(10.0, 10.0, 20.0, 5.0),
        color: PdfColor::white(),
        rotation_deg: 0.0,
    });
    assert!(draft.is_dirty());
    assert!(draft.can_undo());
    assert!(!draft.can_redo());
    assert_eq!(draft.operations().len(), 1);

    assert!(draft.undo());
    assert!(!draft.is_dirty());
    assert!(!draft.can_undo());
    assert!(draft.can_redo());
    assert_eq!(draft.operations().len(), 0);

    assert!(draft.redo());
    assert_eq!(draft.operations().len(), 1);
}

#[test]
fn push_clears_redo_stack() {
    let mut draft = EditDraft::new();
    draft.push(EditOperation::CoverRect {
        page: 0,
        rect: PdfRect::new(0.0, 0.0, 1.0, 1.0),
        color: PdfColor::white(),
        rotation_deg: 0.0,
    });
    assert!(draft.undo());
    draft.push(EditOperation::CoverRect {
        page: 0,
        rect: PdfRect::new(1.0, 1.0, 1.0, 1.0),
        color: PdfColor::black(),
        rotation_deg: 0.0,
    });
    assert!(!draft.redo());
}

#[test]
fn replace_redactions_with_covers_preserves_other_ops() {
    let mut draft = EditDraft::new();
    draft.push(EditOperation::RedactRect {
        page: 0,
        rect: PdfRect::new(1.0, 2.0, 30.0, 10.0),
    });
    draft.push(EditOperation::AddText {
        page: 0,
        x: 5.0,
        y: 6.0,
        text: "hola".to_owned(),
        font_size: 12.0,
        color: PdfColor::black(),
        family: PdfFontFamily::Helvetica,
        bold: false,
        italic: false,
        rotation_deg: 0.0,
    });

    let converted = draft.replace_redactions_with_covers(PdfColor::white());

    assert_eq!(converted, 1);
    assert_eq!(
        draft.operations()[0],
        EditOperation::CoverRect {
            page: 0,
            rect: PdfRect::new(1.0, 2.0, 30.0, 10.0),
            color: PdfColor::white(),
            rotation_deg: 0.0,
        }
    );
    assert!(matches!(
        draft.operations()[1],
        EditOperation::AddText { .. }
    ));
}

#[test]
fn stable_ids_survive_update_remove_and_undo_redo() {
    let mut draft = EditDraft::new();
    let id1 = draft.push_with_id(EditOperation::CoverRect {
        page: 0,
        rect: PdfRect::new(1.0, 2.0, 10.0, 5.0),
        color: PdfColor::white(),
        rotation_deg: 0.0,
    });
    let id2 = draft.push_with_id(EditOperation::AddText {
        page: 0,
        x: 10.0,
        y: 20.0,
        text: "uno".to_owned(),
        font_size: 12.0,
        color: PdfColor::black(),
        family: PdfFontFamily::Times,
        bold: true,
        italic: false,
        rotation_deg: 0.0,
    });
    assert_ne!(id1, id2);
    assert!(draft.update(
        id2,
        EditOperation::AddText {
            page: 0,
            x: 15.0,
            y: 25.0,
            text: "dos".to_owned(),
            font_size: 14.0,
            color: PdfColor::black(),
            family: PdfFontFamily::Courier,
            bold: false,
            italic: true,
            rotation_deg: 0.0,
        }
    ));
    assert!(draft.remove(id1));
    assert_eq!(draft.ids(), &[id2]);

    assert!(draft.undo());
    assert_eq!(draft.ids(), &[id1, id2]);
    assert!(draft.undo());
    assert!(matches!(
        draft.find(id2).map(|(_, op)| op),
        Some(EditOperation::AddText { text, .. }) if text == "uno"
    ));
    assert!(draft.redo());
    assert!(matches!(
        draft.find(id2).map(|(_, op)| op),
        Some(EditOperation::AddText { text, .. }) if text == "dos"
    ));
}

#[test]
fn font_family_maps_to_standard_pdf_names() {
    assert_eq!(
        PdfFontFamily::Helvetica.base_font_name(false, false),
        "Helvetica"
    );
    assert_eq!(
        PdfFontFamily::Helvetica.base_font_name(true, true),
        "Helvetica-BoldOblique"
    );
    assert_eq!(
        PdfFontFamily::Times.base_font_name(false, false),
        "Times-Roman"
    );
    assert_eq!(
        PdfFontFamily::Courier.base_font_name(true, false),
        "Courier-Bold"
    );
}

#[test]
fn group_page_text_blocks_splits_paragraphs_and_preserves_indent() {
    let mut chars = Vec::new();
    let push_line = |chars: &mut Vec<crate::TextChar>, x0: f32, y: f32, text: &str| {
        let mut x = x0;
        for ch in text.chars() {
            chars.push(crate::TextChar {
                ch,
                x,
                y,
                width: 6.0,
                height: 11.0,
                style: crate::TextStyle::default(),
            });
            x += 6.0;
        }
    };
    push_line(&mut chars, 64.0, 50.0, "Decisiones estrategicas:");
    push_line(&mut chars, 50.0, 64.0, "Segunda linea del mismo parrafo.");
    push_line(&mut chars, 64.0, 96.0, "Decisiones tacticas:");
    push_line(&mut chars, 50.0, 110.0, "Otro parrafo distinto abajo.");

    let blocks = group_page_text_blocks(
        0,
        &crate::PageText {
            chars,
            font_names: Vec::new(),
        },
    );
    assert_eq!(blocks.len(), 2, "blocks: {blocks:?}");
    assert!(blocks[0].text.starts_with("Decisiones estrategicas:"));
    assert!(blocks[0].first_line_indent > 10.0);
    assert!(blocks[1].text.starts_with("Decisiones tacticas:"));
}

#[test]
fn group_page_text_blocks_does_not_indent_centered_lines() {
    let mut chars = Vec::new();
    let push_line = |chars: &mut Vec<crate::TextChar>, x0: f32, y: f32, text: &str| {
        let mut x = x0;
        for ch in text.chars() {
            chars.push(crate::TextChar {
                ch,
                x,
                y,
                width: 10.0,
                height: 20.0,
                style: crate::TextStyle {
                    font_size: 20.0,
                    ..crate::TextStyle::default()
                },
            });
            x += 10.0;
        }
    };
    // Línea 1 centrada: 10 chars (100 pt) entre x=120..220; línea 2: 14 chars (140 pt) x=100..240.
    push_line(&mut chars, 120.0, 50.0, "DONQUIJOTE");
    push_line(&mut chars, 100.0, 74.0, "DELAMANCHAABCD");

    let blocks = group_page_text_blocks(
        0,
        &crate::PageText {
            chars,
            font_names: Vec::new(),
        },
    );
    assert_eq!(blocks.len(), 1);
    assert_eq!(blocks[0].first_line_indent, 0.0);
}

#[test]
fn wrap_text_lines_reflows_according_to_box_width() {
    let text = "Una decision puede considerarse estrategica cuando afecta al futuro.";
    let wide = wrap_text_lines(text, 400.0, 11.0, PdfFontFamily::Helvetica, false, 0.0);
    let narrow = wrap_text_lines(text, 120.0, 11.0, PdfFontFamily::Helvetica, false, 0.0);
    assert!(wide.len() < narrow.len());
    assert_eq!(narrow.join(" "), text);
}

#[test]
fn group_page_text_blocks_ignores_non_finite_chars_and_sizes() {
    let chars = vec![
        crate::TextChar {
            ch: 'X',
            x: f32::NAN,
            y: 10.0,
            width: 6.0,
            height: 11.0,
            style: crate::TextStyle::default(),
        },
        crate::TextChar {
            ch: 'Y',
            x: 20.0,
            y: f32::INFINITY,
            width: 6.0,
            height: 11.0,
            style: crate::TextStyle::default(),
        },
        crate::TextChar {
            ch: 'A',
            x: 40.0,
            y: 50.0,
            width: 7.0,
            height: 12.0,
            style: crate::TextStyle {
                font_size: f32::NAN,
                ..crate::TextStyle::default()
            },
        },
        crate::TextChar {
            ch: 'B',
            x: 47.0,
            y: 50.0,
            width: 7.0,
            height: 12.0,
            style: crate::TextStyle {
                font_size: f32::INFINITY,
                ..crate::TextStyle::default()
            },
        },
    ];
    let blocks = group_page_text_blocks(
        0,
        &crate::PageText {
            chars,
            font_names: Vec::new(),
        },
    );
    assert_eq!(blocks.len(), 1);
    assert_eq!(blocks[0].text, "AB");
    assert!(blocks[0].rect.x.is_finite());
    assert!(blocks[0].rect.y.is_finite());
    assert!(blocks[0].rect.width.is_finite());
    assert!(blocks[0].rect.height.is_finite());
    assert!(blocks[0].font_size.is_finite() && blocks[0].font_size >= 6.0);
    assert!(blocks[0].line_height.is_finite());
    assert!(blocks[0].first_line_indent.is_finite());
}

#[test]
fn wrap_text_lines_handles_non_finite_inputs() {
    let lines = wrap_text_lines(
        "hola mundo",
        f32::NAN,
        f32::INFINITY,
        PdfFontFamily::Helvetica,
        false,
        f32::NAN,
    );
    assert!(!lines.is_empty());
    assert_eq!(
        estimate_text_width("hola", f32::NAN, PdfFontFamily::Helvetica, false),
        0.0
    );
    assert_eq!(
        estimate_text_width("hola", f32::INFINITY, PdfFontFamily::Helvetica, false),
        0.0
    );
}

#[test]
fn estimate_text_width_matches_helvetica_afm_metrics() {
    // Ancho AFM exacto de "escritor" en Helvetica 11pt:
    // e(556)+s(500)+c(500)+r(333)+i(222)+t(278)+o(556)+r(333) = 3278 / 1000 * 11 = 36.058 pt.
    let w = estimate_text_width("escritor", 11.0, PdfFontFamily::Helvetica, false);
    assert!((w - 36.058).abs() < 0.05, "w: {w}");
    // Con fuente en negrita debe ser estrictamente mayor.
    let w_bold = estimate_text_width("escritor", 11.0, PdfFontFamily::Helvetica, true);
    assert!(w_bold > w, "w_bold: {w_bold}, w: {w}");

    // Validación contra métricas reales de arialbd.ttf y timesbd.ttf.
    let mach = estimate_text_width("Miguel de Machetete", 10.0, PdfFontFamily::Helvetica, true);
    assert!((mach - 97.80).abs() < 0.25, "mach: {mach}");
    let mancha = estimate_text_width("DE LA MANCHA", 10.0, PdfFontFamily::Helvetica, true);
    assert!((mancha - 77.22).abs() < 0.25, "mancha: {mancha}");
    let em_dash = estimate_text_width("NOSé ————", 10.0, PdfFontFamily::Times, true);
    assert!((em_dash - 67.50).abs() < 0.25, "em_dash: {em_dash}");
}

#[test]
fn wrap_lines_breaks_on_internal_hyphens_without_overflow() {
    let lines = wrap_text_lines(
        "DON QUIJOTE DE LA MANCHA UNEFA-GUACARA",
        100.0,
        12.0,
        PdfFontFamily::Helvetica,
        true,
        0.0,
    );
    assert!(
        lines.iter().any(|l| l == "UNEFA-") && lines.iter().any(|l| l == "GUACARA"),
        "debe dividir UNEFA-GUACARA tras el guion: {lines:?}"
    );

    let bold = TextSpanStyle::new(PdfFontFamily::Helvetica, true, false, PdfColor::black());
    let spans = vec![TextSpan {
        text: "UNEFA-GUACARA".to_owned(),
        style: bold,
    }];
    let styled = wrap_styled_lines("UNEFA-GUACARA", &spans, 70.0, 12.0, bold, 0.0);
    let texts: Vec<String> = styled
        .iter()
        .map(|row| row.iter().map(|s| s.text.as_str()).collect())
        .collect();
    assert_eq!(texts, vec!["UNEFA-", "GUACARA"]);

    // Palabra sin espacios más ancha que el cuadro: se parte por carácter sin desbordar.
    let long = wrap_text_lines(
        "AGUAFUERTENosé",
        95.0,
        16.0,
        PdfFontFamily::Times,
        true,
        0.0,
    );
    assert!(long.len() >= 2, "debe partir AGUAFUERTENosé: {long:?}");
    for row in &long {
        assert!(
            estimate_text_width(row, 16.0, PdfFontFamily::Times, true) <= 95.0,
            "línea desbordada: {row:?} en {long:?}"
        );
    }
    assert_eq!(long.concat(), "AGUAFUERTENosé");
}

#[test]
fn group_page_text_blocks_detects_center_and_right_alignment() {
    let push_line = |chars: &mut Vec<crate::TextChar>, x0: f32, y: f32, text: &str| {
        let mut x = x0;
        for ch in text.chars() {
            chars.push(crate::TextChar {
                ch,
                x,
                y,
                width: 8.0,
                height: 14.0,
                style: crate::TextStyle {
                    font_size: 14.0,
                    ..crate::TextStyle::default()
                },
            });
            x += 8.0;
        }
    };

    let mut center_chars = Vec::new();
    push_line(&mut center_chars, 140.0, 40.0, "TITULO");
    push_line(&mut center_chars, 108.0, 58.0, "SUBTITULO LARGO");
    let center_blocks = group_page_text_blocks(
        0,
        &crate::PageText {
            chars: center_chars,
            font_names: Vec::new(),
        },
    );
    assert_eq!(center_blocks.len(), 1);
    assert_eq!(center_blocks[0].align, PdfTextAlign::Center);
    assert_eq!(center_blocks[0].first_line_indent, 0.0);

    let mut right_chars = Vec::new();
    push_line(&mut right_chars, 220.0, 120.0, "UNO");
    push_line(&mut right_chars, 164.0, 138.0, "DERECHA123");
    let right_blocks = group_page_text_blocks(
        0,
        &crate::PageText {
            chars: right_chars,
            font_names: Vec::new(),
        },
    );
    assert_eq!(right_blocks.len(), 1);
    assert_eq!(right_blocks[0].align, PdfTextAlign::Right);
}

#[test]
fn group_page_text_blocks_keeps_adjacent_table_columns_separate() {
    let mut chars = Vec::new();
    let push_line = |chars: &mut Vec<crate::TextChar>, x0: f32, y: f32, text: &str| {
        let mut x = x0;
        for ch in text.chars() {
            chars.push(crate::TextChar {
                ch,
                x,
                y,
                width: 6.0,
                height: 11.0,
                style: crate::TextStyle {
                    font_size: 11.0,
                    ..crate::TextStyle::default()
                },
            });
            x += 6.0;
        }
    };
    push_line(&mut chars, 40.0, 80.0, "Columna1");
    push_line(&mut chars, 120.0, 80.0, "Columna2");
    let blocks = group_page_text_blocks(
        0,
        &crate::PageText {
            chars,
            font_names: Vec::new(),
        },
    );
    assert_eq!(
        blocks.len(),
        2,
        "debe separar columnas de tabla: {blocks:?}"
    );
}

#[test]
fn group_page_text_blocks_stitches_same_line_fragments_and_out_of_order_runs() {
    let mut chars = Vec::new();
    let push_run = |chars: &mut Vec<crate::TextChar>, x0: f32, y: f32, text: &str| {
        let mut x = x0;
        for ch in text.chars() {
            chars.push(crate::TextChar {
                ch,
                x,
                y,
                width: 6.0,
                height: 12.0,
                style: crate::TextStyle {
                    font_size: 12.0,
                    ..crate::TextStyle::default()
                },
            });
            x += 6.0;
        }
        chars.push(crate::TextChar {
            ch: '\n',
            x,
            y,
            width: 0.0,
            height: 12.0,
            style: crate::TextStyle::default(),
        });
    };

    // Corridas desordenadas de la misma línea física separadas por '\n'.
    push_run(&mut chars, 50.0, 50.0, "El Ingenioso");
    push_run(&mut chars, 266.0, 50.0, "la Mancha, escrita por el");
    push_run(&mut chars, 128.0, 50.5, "Hidalgo Don Quijote de");
    // Segunda línea con interlineado amplio (gap = 10 pt ≈ 0.83 * h).
    push_run(&mut chars, 50.0, 72.0, "celebre escritor");
    push_run(&mut chars, 152.0, 72.0, "espanol Miguel de Cervantes");

    let blocks = group_page_text_blocks(
        0,
        &crate::PageText {
            chars,
            font_names: Vec::new(),
        },
    );
    assert_eq!(blocks.len(), 1, "blocks: {blocks:?}");
    assert_eq!(
        blocks[0].text,
        "El Ingenioso Hidalgo Don Quijote de la Mancha, escrita por el celebre escritor espanol Miguel de Cervantes"
    );
}

#[test]
fn group_page_text_blocks_handles_airy_spacing_and_splits_on_wider_para_gap() {
    let mut chars = Vec::new();
    let push_line = |chars: &mut Vec<crate::TextChar>, x0: f32, y: f32, text: &str| {
        let mut x = x0;
        for ch in text.chars() {
            chars.push(crate::TextChar {
                ch,
                x,
                y,
                width: 6.0,
                height: 11.0,
                style: crate::TextStyle {
                    font_size: 11.0,
                    ..crate::TextStyle::default()
                },
            });
            x += 6.0;
        }
    };
    // Párrafo 1 con interlineado 2× uniforme (gap = 11 pt = 1.0 * h).
    push_line(&mut chars, 50.0, 40.0, "Primera linea del parrafo.");
    push_line(&mut chars, 50.0, 62.0, "Segunda linea del parrafo.");
    push_line(&mut chars, 50.0, 84.0, "Tercera linea del parrafo.");
    // Párrafo 2 tras un hueco mayor (gap = 22 pt = 2.0 * h).
    push_line(&mut chars, 50.0, 117.0, "Inicio del segundo parrafo.");

    let blocks = group_page_text_blocks(
        0,
        &crate::PageText {
            chars,
            font_names: Vec::new(),
        },
    );
    assert_eq!(blocks.len(), 2, "blocks: {blocks:?}");
    assert!(blocks[0].text.contains("Primera linea"));
    assert!(blocks[0].text.contains("Tercera linea"));
    assert!(blocks[1].text.starts_with("Inicio del segundo"));
}

#[test]
fn group_page_text_blocks_splits_on_indented_new_paragraph_without_extra_gap() {
    let mut chars = Vec::new();
    let push_line = |chars: &mut Vec<crate::TextChar>, x0: f32, y: f32, text: &str| {
        let mut x = x0;
        for ch in text.chars() {
            chars.push(crate::TextChar {
                ch,
                x,
                y,
                width: 6.0,
                height: 11.0,
                style: crate::TextStyle {
                    font_size: 11.0,
                    ..crate::TextStyle::default()
                },
            });
            x += 6.0;
        }
    };
    push_line(&mut chars, 72.0, 50.0, "Primer parrafo con sangria.");
    push_line(&mut chars, 50.0, 65.0, "Continuacion al margen.");
    push_line(&mut chars, 72.0, 80.0, "Segundo parrafo con sangria.");
    push_line(&mut chars, 50.0, 95.0, "Continuacion del segundo.");

    let blocks = group_page_text_blocks(
        0,
        &crate::PageText {
            chars,
            font_names: Vec::new(),
        },
    );
    assert_eq!(blocks.len(), 2, "blocks: {blocks:?}");
    assert!(blocks[0].text.contains("Primer parrafo"));
    assert!(blocks[1].text.contains("Segundo parrafo"));
}

#[test]
fn group_page_text_blocks_splits_on_font_size_and_dominant_style() {
    let mut chars = Vec::new();
    let push_styled = |chars: &mut Vec<crate::TextChar>,
                       x0: f32,
                       y: f32,
                       text: &str,
                       fs: f32,
                       bold: bool,
                       italic: bool| {
        let mut x = x0;
        for ch in text.chars() {
            chars.push(crate::TextChar {
                ch,
                x,
                y,
                width: fs * 0.5,
                height: fs,
                style: crate::TextStyle {
                    font_size: fs,
                    is_bold: bold,
                    is_italic: italic,
                    ..crate::TextStyle::default()
                },
            });
            x += fs * 0.5;
        }
    };
    push_styled(
        &mut chars,
        50.0,
        40.0,
        "A. PLANIFICACION",
        14.0,
        true,
        false,
    );
    push_styled(
        &mut chars,
        50.0,
        58.0,
        "(ENGAGEMENT LETTER)",
        14.0,
        true,
        true,
    );
    push_styled(
        &mut chars,
        50.0,
        76.0,
        "1. Marco Juridico y Metodologico",
        12.0,
        true,
        false,
    );
    // Un párrafo normal con una palabra en negrita al principio debe mantenerse unido.
    push_styled(&mut chars, 50.0, 120.0, "La Carta ", 11.0, true, false);
    push_styled(
        &mut chars,
        99.5,
        120.0,
        "de compromiso legal y formal.",
        11.0,
        false,
        false,
    );
    push_styled(
        &mut chars,
        50.0,
        135.0,
        "Define alcance y responsabilidades.",
        11.0,
        false,
        false,
    );

    let blocks = group_page_text_blocks(
        0,
        &crate::PageText {
            chars,
            font_names: Vec::new(),
        },
    );
    assert_eq!(blocks.len(), 4, "blocks: {blocks:?}");
    assert_eq!(blocks[0].font_size, 14.0);
    assert!(!blocks[0].italic);
    assert!(blocks[1].italic);
    assert_eq!(blocks[2].font_size, 12.0);
    assert!(blocks[3].text.contains("La Carta de compromiso"));
    assert!(blocks[3].text.contains("Define alcance"));
    assert!(
        blocks[3]
            .spans
            .iter()
            .any(|s| s.style.bold && s.text.contains("Carta")),
        "debe conservar el tramo en negrita dentro del párrafo: {:?}",
        blocks[3].spans
    );
    assert!(
        blocks[3]
            .spans
            .iter()
            .any(|s| !s.style.bold && s.text.contains("Define alcance")),
        "debe conservar el tramo normal dentro del párrafo: {:?}",
        blocks[3].spans
    );
}

#[test]
fn sync_and_wrap_styled_lines_preserve_inline_bold_and_italic() {
    let regular = TextSpanStyle::new(PdfFontFamily::Helvetica, false, false, PdfColor::black());
    let bold = TextSpanStyle::new(PdfFontFamily::Helvetica, true, false, PdfColor::black());
    let bold_italic = TextSpanStyle::new(PdfFontFamily::Helvetica, true, true, PdfColor::black());
    let old = "La Carta (Letter) formal.";
    let mut spans = vec![
        TextSpan {
            text: "La ".to_owned(),
            style: regular,
        },
        TextSpan {
            text: "Carta ".to_owned(),
            style: bold,
        },
        TextSpan {
            text: "(Letter)".to_owned(),
            style: bold_italic,
        },
        TextSpan {
            text: " formal.".to_owned(),
            style: regular,
        },
    ];

    // Añadir texto al final mantiene intactos negrita y negrita+cursiva.
    let appended = "La Carta (Letter) formal. texto de edicion";
    sync_text_spans(&mut spans, old, appended, regular);
    assert_eq!(
        spans.iter().map(|s| s.text.as_str()).collect::<String>(),
        appended
    );
    assert_eq!(spans[1].style, bold);
    assert_eq!(spans[2].style, bold_italic);
    assert_eq!(spans[3].style, regular);

    // Editar dentro de la palabra en negrita hereda negrita sin tocar el resto.
    let edited = "La Guía (Letter) formal. texto de edicion";
    sync_text_spans(&mut spans, appended, edited, regular);
    assert_eq!(
        spans.iter().map(|s| s.text.as_str()).collect::<String>(),
        edited
    );
    assert!(
        spans
            .iter()
            .any(|s| s.style == bold && s.text.contains("Guía"))
    );
    assert!(
        spans
            .iter()
            .any(|s| s.style == bold_italic && s.text == "(Letter)")
    );

    let wrapped = wrap_styled_lines(edited, &spans, 95.0, 11.0, regular, 0.0);
    assert!(
        wrapped.len() >= 2,
        "debe envolver en varias líneas: {wrapped:?}"
    );
    let flat: Vec<&TextSpan> = wrapped.iter().flat_map(|l| l.iter()).collect();
    assert!(
        flat.iter()
            .any(|s| s.style == bold && s.text.contains("Guía"))
    );
    assert!(
        flat.iter()
            .any(|s| s.style == bold_italic && s.text.contains("Letter"))
    );
}

#[test]
fn apply_style_to_char_range_styles_single_word_and_collapses_when_uniform() {
    let base = TextSpanStyle::new(PdfFontFamily::Helvetica, false, false, PdfColor::black());
    let text = "Hola AGONIA adiós";
    let mut spans = Vec::new();

    // Cambia solo "AGONIA" (índices 5..11) a Lora + negrita.
    let uniform = apply_style_to_char_range(&mut spans, text, base, 5, 11, |st| {
        st.family = PdfFontFamily::Lora;
        st.bold = true;
    });
    assert!(uniform.is_none());
    assert_eq!(
        spans.iter().map(|s| s.text.as_str()).collect::<String>(),
        text
    );
    let word_style = style_at_char_range(&spans, text, base, 5, 11);
    assert_eq!(word_style.family, PdfFontFamily::Lora);
    assert!(word_style.bold);
    assert_eq!(
        style_at_char_range(&spans, text, base, 0, 4).family,
        PdfFontFamily::Helvetica
    );

    // Si se selecciona todo el párrafo con el mismo estilo, colapsa a spans vacío.
    let collapsed = apply_style_to_char_range(&mut spans, text, base, 0, 17, |st| {
        st.family = PdfFontFamily::Poppins;
        st.bold = false;
    });
    assert_eq!(collapsed.map(|s| s.family), Some(PdfFontFamily::Poppins));
    assert!(spans.is_empty());
}

#[test]
fn toggle_list_prefix_switches_and_removes_bullets_and_numbers() {
    let raw = "Uno\n\nDos\nTres";
    let bulleted = toggle_list_prefix(raw, PdfListKind::Bullets);
    assert_eq!(bulleted, "• Uno\n\n• Dos\n• Tres");
    assert_eq!(toggle_list_prefix(&bulleted, PdfListKind::Bullets), raw);

    let numbered = toggle_list_prefix(&bulleted, PdfListKind::Numbers);
    assert_eq!(numbered, "1. Uno\n\n2. Dos\n3. Tres");
    assert_eq!(toggle_list_prefix(&numbered, PdfListKind::Numbers), raw);
}

#[test]
fn apply_style_to_char_range_handles_underline_and_strikethrough() {
    let base = TextSpanStyle::new(PdfFontFamily::Helvetica, false, false, PdfColor::black());
    let text = "Texto subrayado y tachado";
    let mut spans = Vec::new();
    assert!(
        apply_style_to_char_range(&mut spans, text, base, 6, 15, |st| st.underline = true)
            .is_none()
    );
    assert!(
        apply_style_to_char_range(&mut spans, text, base, 18, 25, |st| {
            st.strikethrough = true;
        })
        .is_none()
    );
    assert!(style_at_char_range(&spans, text, base, 6, 15).underline);
    assert!(!style_at_char_range(&spans, text, base, 6, 15).strikethrough);
    assert!(style_at_char_range(&spans, text, base, 18, 25).strikethrough);
}

#[test]
fn script_scaling_and_tracking_affect_widths_and_wrapping() {
    let normal_w = estimate_text_width("H2O", 12.0, PdfFontFamily::Helvetica, false);
    let tracked_w =
        estimate_text_width_with_tracking("H2O", 12.0, PdfFontFamily::Helvetica, false, 2.0);
    assert!((tracked_w - (normal_w + 6.0)).abs() < 0.01);

    let wrapped = wrap_text_lines_with_tracking(
        "AAAA BBBB",
        60.0,
        12.0,
        PdfFontFamily::Helvetica,
        false,
        0.0,
        3.0,
    );
    assert!(wrapped.len() >= 2, "tracking debe forzar salto de línea");

    let base = TextSpanStyle::new(PdfFontFamily::Helvetica, false, false, PdfColor::black());
    let text = "x2 + y2";
    let mut spans = Vec::new();
    assert!(
        apply_style_to_char_range(&mut spans, text, base, 1, 2, |st| {
            st.script = PdfTextScript::Superscript;
        })
        .is_none()
    );
    assert!(
        apply_style_to_char_range(&mut spans, text, base, 6, 7, |st| {
            st.script = PdfTextScript::Subscript;
        })
        .is_none()
    );
    assert_eq!(
        style_at_char_range(&spans, text, base, 1, 2).script,
        PdfTextScript::Superscript
    );
    assert_eq!(
        style_at_char_range(&spans, text, base, 6, 7).script,
        PdfTextScript::Subscript
    );
    assert!((PdfTextScript::Superscript.size_scale() - 0.62).abs() < 0.001);
}

#[test]
fn group_page_text_blocks_splits_bullets_and_font_weight_changes() {
    let mut chars = Vec::new();
    let push_line = |chars: &mut Vec<crate::TextChar>,
                     x0: f32,
                     y: f32,
                     text: &str,
                     font_weight: u16,
                     font_id: u32| {
        let mut x = x0;
        for ch in text.chars() {
            chars.push(crate::TextChar {
                ch,
                x,
                y,
                width: 4.5,
                height: 8.1,
                style: crate::TextStyle {
                    font_size: 8.1,
                    is_monospace: true,
                    font_weight,
                    font_id,
                    ..crate::TextStyle::default()
                },
            });
            x += 4.5;
        }
    };

    // Caso real KeyLab p. 6: párrafo en Supply-Medium (500, id 1) seguido de viñetas en Supply-Light (300, id 2).
    push_line(
        &mut chars,
        36.8,
        100.0,
        "You can enter Arturia Mode to have",
        500,
        1,
    );
    push_line(
        &mut chars,
        36.8,
        109.7,
        "perfect control over Arturia software",
        500,
        1,
    );
    push_line(&mut chars, 36.8, 119.4, "in two ways:", 500, 1);
    push_line(
        &mut chars,
        36.8,
        134.9,
        "• Pressing on the main encoder on a track",
        300,
        2,
    );
    push_line(
        &mut chars,
        54.8,
        144.6,
        "that contains an Arturia Plugin",
        300,
        2,
    );
    push_line(&mut chars, 36.8, 160.1, "• Press Prog + Arturia", 300, 2);

    let blocks = group_page_text_blocks(
        0,
        &crate::PageText {
            chars,
            font_names: Vec::new(),
        },
    );
    assert_eq!(blocks.len(), 3, "blocks: {blocks:?}");
    assert_eq!(
        blocks[0].text,
        "You can enter Arturia Mode to have perfect control over Arturia software in two ways:"
    );
    assert_eq!(
        blocks[1].text,
        "• Pressing on the main encoder on a track that contains an Arturia Plugin"
    );
    assert_eq!(blocks[2].text, "• Press Prog + Arturia");
}

#[test]
fn move_z_order_remove_many_and_commit_replace_many_undo_atomically() {
    let mut draft = EditDraft::new();
    let cover = |x: f32| EditOperation::CoverRect {
        page: 0,
        rect: PdfRect::new(x, 10.0, 40.0, 20.0),
        color: PdfColor::white(),
        rotation_deg: 0.0,
    };
    let a = draft.push_with_id(cover(10.0));
    let b = draft.push_with_id(cover(60.0));
    let c = draft.push_with_id(cover(110.0));

    assert!(draft.move_z_order(a, ZOrderAction::BringForward));
    assert_eq!(draft.ids(), &[b, a, c]);
    assert!(draft.move_z_order(a, ZOrderAction::BringToFront));
    assert_eq!(draft.ids(), &[b, c, a]);
    assert!(draft.move_z_order(a, ZOrderAction::SendToBack));
    assert_eq!(draft.ids(), &[a, b, c]);
    assert!(!draft.move_z_order(a, ZOrderAction::SendToBack));

    assert!(draft.undo());
    assert_eq!(draft.ids(), &[b, c, a]);
    assert!(draft.redo());
    assert_eq!(draft.ids(), &[a, b, c]);

    let a_before = draft.find(a).expect("a").1.clone();
    let b_before = draft.find(b).expect("b").1.clone();
    let a_after = cover(20.0);
    let b_after = cover(70.0);
    assert!(draft.commit_replace_many(&[
        (a, a_before.clone(), a_after.clone()),
        (b, b_before.clone(), b_after.clone()),
    ]));
    assert_eq!(draft.find(a).expect("a").1, &a_after);
    assert_eq!(draft.find(b).expect("b").1, &b_after);
    assert!(draft.undo());
    assert_eq!(draft.find(a).expect("a").1, &a_before);
    assert_eq!(draft.find(b).expect("b").1, &b_before);

    assert_eq!(draft.remove_many(&[a, c]), 2);
    assert_eq!(draft.ids(), &[b]);
    assert!(draft.undo());
    assert_eq!(draft.ids(), &[a, b, c]);
}
