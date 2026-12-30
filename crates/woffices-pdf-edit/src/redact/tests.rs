use lopdf::StringFormat;

use super::fonts::helvetica_widths;
use super::replace_text::replace_in_tokens;
use super::xobjects::resolve_resource;
use super::*;
use crate::encoding::FontEncoding;

#[test]
fn matrix_composition_applies_rightmost_first() {
    let translate = Matrix::translate(10.0, 20.0);
    let scale = Matrix::new(2.0, 0.0, 0.0, 2.0, 0.0, 0.0);
    let combined = translate.mul(scale);
    assert_eq!(combined.apply(3.0, 4.0), (16.0, 28.0));
}

#[test]
fn user_rect_containment_and_overlap() {
    let area = UserRect {
        x0: 10.0,
        y0: 10.0,
        x1: 30.0,
        y1: 20.0,
    };
    let inside = UserRect {
        x0: 12.0,
        y0: 12.0,
        x1: 18.0,
        y1: 16.0,
    };
    let outside = UserRect {
        x0: 31.0,
        y0: 12.0,
        x1: 40.0,
        y1: 16.0,
    };
    assert!(area.contains(inside));
    assert!(area.intersects(inside));
    assert!(!area.intersects(outside));
}

#[test]
fn helvetica_advances_match_afm() {
    let font = FontInfo {
        kind: FontKind::Simple {
            widths: helvetica_widths(),
        },
        encoding: FontEncoding::winansi(),
        is_subset: false,
        is_bold: false,
        is_italic: false,
    };
    assert_eq!(font.advance(b'S'), Some(0.667));
    assert_eq!(font.advance(b'i'), Some(0.222));
    assert_eq!(font.advance(b' '), Some(0.278));
}

#[test]
fn replace_in_tokens_preserves_tj_kerning_outside_match() {
    let mut tokens = vec![
        Token::Text(b"Hola".to_vec()),
        Token::Skip(-20.0),
        Token::Text(b" mun".to_vec()),
        Token::Skip(15.0),
        Token::Text(b"do!".to_vec()),
    ];
    let enc = FontEncoding::winansi();
    let changed = replace_in_tokens(&mut tokens, "mundo", "Woffices", &enc).expect("replace");
    assert!(changed);
    assert!(matches!(&tokens[0], Token::Text(b) if b == b"Hola"));
    assert!(matches!(&tokens[1], Token::Skip(v) if (*v + 20.0).abs() < 0.001));
    assert!(matches!(&tokens[2], Token::Text(b) if b == b" Woffices!"));
}

#[test]
fn remove_text_for_textbox_handles_sequential_tj_indirect_widths_and_dominant_font() {
    let mut doc = Document::with_version("1.5");
    let widths_ref = doc.add_object(Object::Array(
        helvetica_widths()[32..127]
            .iter()
            .map(|w| Object::Real((*w * 1000.0).round()))
            .collect(),
    ));
    let bold_font = doc.add_object(Dictionary::from_iter([
        ("Type", Object::Name(b"Font".to_vec())),
        ("Subtype", Object::Name(b"Type1".to_vec())),
        ("BaseFont", Object::Name(b"Arial-BoldMT".to_vec())),
        ("FirstChar", Object::Integer(32)),
        ("LastChar", Object::Integer(126)),
        ("Widths", Object::Reference(widths_ref)),
    ]));
    let reg_font = doc.add_object(Dictionary::from_iter([
        ("Type", Object::Name(b"Font".to_vec())),
        ("Subtype", Object::Name(b"Type1".to_vec())),
        ("BaseFont", Object::Name(b"ArialMT".to_vec())),
        ("FirstChar", Object::Integer(32)),
        ("LastChar", Object::Integer(126)),
        ("Widths", Object::Reference(widths_ref)),
    ]));
    let resources = Dictionary::from_iter([(
        "Font",
        Object::Dictionary(Dictionary::from_iter([
            ("FB", Object::Reference(bold_font)),
            ("FR", Object::Reference(reg_font)),
        ])),
    )]);
    // Línea mixta: "Label: " (FB, 7 glifos) + "Cuerpo largo de texto real" (FR, 26 glifos)
    // emitidos como dos Tj consecutivos sin Td intermedio.
    let content_id = doc.add_object(Stream::new(
        Dictionary::new(),
        b"BT /FB 10 Tf 40 100 Td (Label: ) Tj /FR 10 Tf (Cuerpo largo de texto real) Tj ET"
            .to_vec(),
    ));
    let page_id = doc.add_object(Dictionary::from_iter([
        ("Type", Object::Name(b"Page".to_vec())),
        (
            "MediaBox",
            Object::Array(vec![0.into(), 0.into(), 400.into(), 200.into()]),
        ),
        ("Resources", Object::Dictionary(resources)),
        ("Contents", Object::Reference(content_id)),
    ]));
    let pages_id = doc.add_object(Dictionary::from_iter([
        ("Type", Object::Name(b"Pages".to_vec())),
        ("Kids", Object::Array(vec![Object::Reference(page_id)])),
        ("Count", Object::Integer(1)),
    ]));
    let catalog_id = doc.add_object(Dictionary::from_iter([
        ("Type", Object::Name(b"Catalog".to_vec())),
        ("Pages", Object::Reference(pages_id)),
    ]));
    doc.trailer.set("Root", Object::Reference(catalog_id));

    let line_rect = UserRect {
        x0: 40.0,
        y0: 96.0,
        x1: 215.0,
        y1: 112.0,
    };
    let meta = remove_text_for_textbox(&mut doc, page_id, 0, &[line_rect], Path::new("t.pdf"))
        .expect("remove text");
    let picked = meta[0].as_ref().expect("meta");
    assert_eq!(
        picked.font_name.as_deref(),
        Some(b"FR".as_slice()),
        "debe preferir la fuente mayoritaria del párrafo (FR) sobre la etiqueta inicial (FB)"
    );
    let raw = doc.get_page_content(page_id).expect("content");
    let text = String::from_utf8_lossy(&raw);
    assert!(
        !text.contains("texto real"),
        "no deben quedar glifos residuales: {text}"
    );
}

fn build_type0_font(
    doc: &mut Document,
    encoding_name: &[u8],
    indirect_w_subarray: bool,
) -> ObjectId {
    let w_entry = if indirect_w_subarray {
        let sub = doc.add_object(Object::Array(vec![500.into(), 700.into(), 600.into()]));
        Object::Array(vec![
            1.into(),
            Object::Reference(sub),
            10.into(),
            700.into(),
            400.into(),
        ])
    } else {
        Object::Array(vec![
            1.into(),
            Object::Array(vec![500.into(), 700.into(), 600.into()]),
            10.into(),
            700.into(),
            400.into(),
        ])
    };
    let desc = doc.add_object(Dictionary::from_iter([
        ("Type", Object::Name(b"Font".to_vec())),
        ("Subtype", Object::Name(b"CIDFontType2".to_vec())),
        ("BaseFont", Object::Name(b"ABCDEF+Roboto".to_vec())),
        ("DW", Object::Integer(1000)),
        ("W", w_entry),
    ]));
    doc.add_object(Dictionary::from_iter([
        ("Type", Object::Name(b"Font".to_vec())),
        ("Subtype", Object::Name(b"Type0".to_vec())),
        ("BaseFont", Object::Name(b"ABCDEF+Roboto".to_vec())),
        ("Encoding", Object::Name(encoding_name.to_vec())),
        (
            "DescendantFonts",
            Object::Array(vec![Object::Reference(desc)]),
        ),
    ]))
}

#[test]
fn parse_cid_widths_resolves_indirect_subarrays_and_large_ranges() {
    let mut doc = Document::with_version("1.5");
    let font_id = build_type0_font(&mut doc, b"Identity-H", true);
    let dict = doc.get_object(font_id).unwrap().as_dict().unwrap();
    let info = FontInfo::from_dict(&doc, dict);
    assert!(info.is_type0());
    assert_eq!(info.encoding.code_len(), 2);
    assert!((info.glyph_advance(&[0x00, 0x01]) - 0.5).abs() < f32::EPSILON);
    assert!((info.glyph_advance(&[0x00, 0x02]) - 0.7).abs() < f32::EPSILON);
    assert!((info.glyph_advance(&[0x02, 0xBC]) - 0.4).abs() < f32::EPSILON);
    assert!((info.glyph_advance(&[0x03, 0x00]) - 1.0).abs() < f32::EPSILON);
}

#[test]
fn redacts_type0_identity_h_glyph_by_glyph_preserving_hex_and_kerning() {
    let mut doc = Document::with_version("1.5");
    let font_id = build_type0_font(&mut doc, b"Identity-H", true);
    let info = FontInfo::from_dict(&doc, doc.get_object(font_id).unwrap().as_dict().unwrap());
    let text = TextState {
        font: Some(b"F1".to_vec()),
        size: 10.0,
        matrix: Matrix::translate(10.0, 50.0),
        ..TextState::default()
    };
    let original = Operation::new(
        "Tj",
        vec![Object::String(
            vec![0x00, 0x01, 0x00, 0x02, 0x00, 0x03],
            StringFormat::Hexadecimal,
        )],
    );
    // Glifo 1: x=[10..15], glifo 2: x=[15..22], glifo 3: x=[22..28]
    let middle = UserRect {
        x0: 16.0,
        y0: 48.0,
        x1: 21.0,
        y1: 58.0,
    };
    let tokens = text_tokens(&original.operands, 0).expect("tokens");
    let rewritten = rewrite_text(
        &original,
        &tokens,
        &text,
        Matrix::IDENTITY,
        &info,
        &[middle],
    )
    .expect("type0 horizontal redact")
    .expect("keeps outer glyphs");
    assert_eq!(rewritten.operator, "TJ");
    let Object::Array(items) = &rewritten.operands[0] else {
        panic!("esperaba array TJ");
    };
    assert_eq!(items.len(), 3);
    assert!(matches!(
        &items[0],
        Object::String(b, StringFormat::Hexadecimal) if b == &[0x00, 0x01]
    ));
    assert!(matches!(&items[1], Object::Real(v) if (*v + 700.0).abs() < 0.1));
    assert!(matches!(
        &items[2],
        Object::String(b, StringFormat::Hexadecimal) if b == &[0x00, 0x03]
    ));
}

#[test]
fn rejects_vertical_type0_redaction_and_strips_without_tounicode_in_pairs() {
    let mut doc = Document::with_version("1.5");
    let v_font_id = build_type0_font(&mut doc, b"Identity-V", false);
    let v_info = FontInfo::from_dict(&doc, doc.get_object(v_font_id).unwrap().as_dict().unwrap());
    let text = TextState {
        font: Some(b"F1".to_vec()),
        size: 10.0,
        matrix: Matrix::translate(10.0, 50.0),
        ..TextState::default()
    };
    let op = Operation::new(
        "Tj",
        vec![Object::String(
            vec![0x00, 0x01, 0x00, 0x02],
            StringFormat::Hexadecimal,
        )],
    );
    let tokens = text_tokens(&op.operands, 0).expect("tokens");
    assert!(
        rewrite_text(
            &op,
            &tokens,
            &text,
            Matrix::IDENTITY,
            &v_info,
            &[UserRect {
                x0: 0.0,
                y0: 0.0,
                x1: 100.0,
                y1: 100.0,
            }],
        )
        .is_err()
    );
    // Fuera del área de redacción, Identity-V se conserva sin bloquear la página.
    assert!(
        rewrite_text(
            &op,
            &tokens,
            &text,
            Matrix::IDENTITY,
            &v_info,
            &[UserRect {
                x0: 250.0,
                y0: 250.0,
                x1: 350.0,
                y1: 350.0,
            }],
        )
        .expect("outside vertical type0 succeeds")
        .is_some()
    );

    let h_font_id = build_type0_font(&mut doc, b"Identity-H", false);
    let h_info = FontInfo::from_dict(&doc, doc.get_object(h_font_id).unwrap().as_dict().unwrap());
    let mut candidates = vec![Vec::new()];
    let test_rects = [UserRect {
        x0: 10.0,
        y0: 45.0,
        x1: 15.0,
        y1: 60.0,
    }];
    let (stripped, changed, _) = strip_glyphs_by_center(
        &op,
        &tokens,
        GlyphStripCtx {
            text: &text,
            ctm: Matrix::IDENTITY,
            font: &h_info,
            rects: &test_rects,
            on_page_level: true,
            candidates: &mut candidates,
        },
    );
    assert!(changed);
    let stripped = stripped.expect("conserva segundo glifo de 2 bytes");
    let Object::Array(items) = &stripped.operands[0] else {
        panic!("esperaba TJ");
    };
    assert!(matches!(
        items.last(),
        Some(Object::String(b, StringFormat::Hexadecimal)) if b == &[0x00, 0x02]
    ));
}

#[test]
fn transform_page_images_moves_and_rotates_without_touching_overlapping_text() {
    let mut doc = Document::with_version("1.5");
    let img_id = doc.add_object(Stream::new(
        Dictionary::from_iter([
            ("Type", Object::Name(b"XObject".to_vec())),
            ("Subtype", Object::Name(b"Image".to_vec())),
            ("Width", Object::Integer(2)),
            ("Height", Object::Integer(2)),
            ("ColorSpace", Object::Name(b"DeviceRGB".to_vec())),
            ("BitsPerComponent", Object::Integer(8)),
        ]),
        vec![255; 12],
    ));
    let xobj = Dictionary::from_iter([("Im0", Object::Reference(img_id))]);
    let res = Dictionary::from_iter([("XObject", Object::Dictionary(xobj))]);
    let raw = b"q 100 0 0 50 40 600 cm /Im0 Do Q BT /F1 12 Tf 50 620 Td (Texto) Tj ET";
    let content_id = doc.add_object(Stream::new(Dictionary::new(), raw.to_vec()));
    let page_id = doc.add_object(Dictionary::from_iter([
        ("Type", Object::Name(b"Page".to_vec())),
        ("Resources", Object::Dictionary(res)),
        ("Contents", Object::Reference(content_id)),
    ]));
    let mut transforms = [ImageTransform {
        original: UserRect {
            x0: 40.0,
            y0: 600.0,
            x1: 140.0,
            y1: 650.0,
        },
        target: UserRect {
            x0: 200.0,
            y0: 500.0,
            x1: 300.0,
            y1: 700.0,
        },
        quarter_turns: 1,
        rotation_deg: 0.0,
        flip_x: false,
        flip_y: false,
        replacement: None,
        layer: woffices_core::ImageLayer::OriginalSlot,
        matched: false,
    }];
    let count = transform_page_images(&mut doc, page_id, 0, &mut transforms, Path::new("out.pdf"))
        .expect("transform ok");
    assert_eq!(count, 1);
    assert!(transforms[0].matched);

    let decoded =
        Content::decode(&doc.get_page_content(page_id).expect("content")).expect("decode");
    assert!(
        decoded.operations.iter().any(|op| op.operator == "Tj"),
        "el texto superpuesto debe permanecer intacto"
    );
    // Comprueba que la matriz efectiva mueve el centro de (90,625) a (250,600).
    let mut stack = Vec::new();
    let mut ctm = Matrix::IDENTITY;
    let mut image_ctm = None;
    for op in &decoded.operations {
        match op.operator.as_str() {
            "q" => stack.push(ctm),
            "Q" => {
                if let Some(prev) = stack.pop() {
                    ctm = prev;
                }
            }
            "cm" => {
                if let Some(m) = matrix_operands(&op.operands, 6) {
                    ctm = ctm.mul(m);
                }
            }
            "Do" => image_ctm = Some(ctm),
            _ => {}
        }
    }
    let b = image_ctm
        .expect("imagen presente")
        .bounds(0.0, 0.0, 1.0, 1.0);
    assert!((b.x0 - 200.0).abs() < 0.1 && (b.x1 - 300.0).abs() < 0.1);
    assert!((b.y0 - 500.0).abs() < 0.1 && (b.y1 - 700.0).abs() < 0.1);
}

#[test]
fn transform_page_images_flips_and_replaces_in_place_without_touching_text() {
    let mut doc = Document::with_version("1.5");
    let img_id = doc.add_object(Stream::new(
        Dictionary::from_iter([
            ("Type", Object::Name(b"XObject".to_vec())),
            ("Subtype", Object::Name(b"Image".to_vec())),
            ("Width", Object::Integer(1)),
            ("Height", Object::Integer(1)),
            ("ColorSpace", Object::Name(b"DeviceRGB".to_vec())),
            ("BitsPerComponent", Object::Integer(8)),
        ]),
        vec![255, 255, 255],
    ));
    let xobj = Dictionary::from_iter([("Im0", Object::Reference(img_id))]);
    let res = Dictionary::from_iter([("XObject", Object::Dictionary(xobj))]);
    let raw = b"q 80 0 0 40 20 500 cm /Im0 Do Q BT /F1 12 Tf 30 515 Td (Super) Tj ET";
    let content_id = doc.add_object(Stream::new(Dictionary::new(), raw.to_vec()));
    let page_id = doc.add_object(Dictionary::from_iter([
        ("Type", Object::Name(b"Page".to_vec())),
        ("Resources", Object::Dictionary(res)),
        ("Contents", Object::Reference(content_id)),
    ]));
    let repl = woffices_core::ReplacementImage {
        pixels: vec![255, 0, 0, 255, 0, 0, 255, 255],
        pixel_width: 2,
        pixel_height: 1,
    };
    let mut transforms = [ImageTransform {
        original: UserRect {
            x0: 20.0,
            y0: 500.0,
            x1: 100.0,
            y1: 540.0,
        },
        target: UserRect {
            x0: 20.0,
            y0: 500.0,
            x1: 100.0,
            y1: 540.0,
        },
        quarter_turns: 0,
        rotation_deg: 0.0,
        flip_x: true,
        flip_y: true,
        replacement: Some(&repl),
        layer: woffices_core::ImageLayer::OriginalSlot,
        matched: false,
    }];
    let count = transform_page_images(&mut doc, page_id, 0, &mut transforms, Path::new("out.pdf"))
        .expect("transform ok");
    assert_eq!(count, 1);

    let decoded =
        Content::decode(&doc.get_page_content(page_id).expect("content")).expect("decode");
    assert!(decoded.operations.iter().any(|op| op.operator == "Tj"));
    let do_name = decoded
        .operations
        .iter()
        .find(|op| op.operator == "Do")
        .and_then(|op| op.operands.first())
        .and_then(|obj| obj.as_name().ok())
        .expect("Do presente");
    assert_eq!(do_name, b"WofImg0");
    assert!(
        resolve_resource(&doc, page_id, b"XObject", b"WofImg0").is_some(),
        "el XObject de reemplazo debe estar registrado en /Resources /XObject"
    );
    // Con flip_x + flip_y, ambos ejes de la CTM efectiva deben quedar invertidos.
    let mut stack = Vec::new();
    let mut ctm = Matrix::IDENTITY;
    let mut image_ctm = None;
    for op in &decoded.operations {
        match op.operator.as_str() {
            "q" => stack.push(ctm),
            "Q" => {
                if let Some(prev) = stack.pop() {
                    ctm = prev;
                }
            }
            "cm" => {
                if let Some(m) = matrix_operands(&op.operands, 6) {
                    ctm = ctm.mul(m);
                }
            }
            "Do" => image_ctm = Some(ctm),
            _ => {}
        }
    }
    let m = image_ctm.expect("matriz efectiva presente");
    assert!(
        m.a < 0.0 && m.d < 0.0,
        "flip H/V debe invertir a y d: {m:?}"
    );
}

#[test]
fn keeps_untouched_type3_and_orphan_type0_outside_redaction_and_rejects_inside() {
    let mut doc = Document::with_version("1.5");
    let type3_id = doc.add_object(Dictionary::from_iter([
        ("Type", Object::Name(b"Font".to_vec())),
        ("Subtype", Object::Name(b"Type3".to_vec())),
        ("FirstChar", Object::Integer(65)),
        ("LastChar", Object::Integer(65)),
        ("Widths", Object::Array(vec![600.into()])),
    ]));
    let type3_info =
        FontInfo::from_dict(&doc, doc.get_object(type3_id).unwrap().as_dict().unwrap());
    let orphan_type0_id = doc.add_object(Dictionary::from_iter([
        ("Type", Object::Name(b"Font".to_vec())),
        ("Subtype", Object::Name(b"Type0".to_vec())),
        ("BaseFont", Object::Name(b"OrphanCID".to_vec())),
        ("Encoding", Object::Name(b"Identity-H".to_vec())),
    ]));
    let orphan_info = FontInfo::from_dict(
        &doc,
        doc.get_object(orphan_type0_id).unwrap().as_dict().unwrap(),
    );

    let text = TextState {
        font: Some(b"F1".to_vec()),
        size: 10.0,
        matrix: Matrix::translate(20.0, 40.0),
        ..TextState::default()
    };
    let far = [UserRect {
        x0: 300.0,
        y0: 300.0,
        x1: 360.0,
        y1: 320.0,
    }];
    let near = [UserRect {
        x0: 18.0,
        y0: 36.0,
        x1: 30.0,
        y1: 50.0,
    }];

    let t3_op = Operation::new("Tj", vec![Object::string_literal(b"A".to_vec())]);
    let t3_tokens = text_tokens(&t3_op.operands, 0).expect("t3 tokens");
    assert!(
        rewrite_text(
            &t3_op,
            &t3_tokens,
            &text,
            Matrix::IDENTITY,
            &type3_info,
            &far
        )
        .expect("type3 far succeeds")
        .is_some()
    );
    assert!(matches!(
        rewrite_text(
            &t3_op,
            &t3_tokens,
            &text,
            Matrix::IDENTITY,
            &type3_info,
            &near
        ),
        Err(crate::error::RewriteError::Type3UnderRedaction)
    ));

    let t0_op = Operation::new(
        "Tj",
        vec![Object::String(vec![0x00, 0x01], StringFormat::Hexadecimal)],
    );
    let t0_tokens = text_tokens(&t0_op.operands, 0).expect("t0 tokens");
    assert!(
        rewrite_text(
            &t0_op,
            &t0_tokens,
            &text,
            Matrix::IDENTITY,
            &orphan_info,
            &far
        )
        .expect("orphan type0 far succeeds")
        .is_some()
    );
    assert!(matches!(
        rewrite_text(
            &t0_op,
            &t0_tokens,
            &text,
            Matrix::IDENTITY,
            &orphan_info,
            &near
        ),
        Err(crate::error::RewriteError::Type0MissingDescendant)
    ));
}

#[test]
fn transform_page_images_detached_lifts_image_out_of_clipping_path() {
    let mut doc = Document::with_version("1.5");
    let img_id = doc.add_object(Stream::new(
        Dictionary::from_iter([
            ("Type", Object::Name(b"XObject".to_vec())),
            ("Subtype", Object::Name(b"Image".to_vec())),
            ("Width", Object::Integer(2)),
            ("Height", Object::Integer(2)),
            ("ColorSpace", Object::Name(b"DeviceRGB".to_vec())),
            ("BitsPerComponent", Object::Integer(8)),
        ]),
        vec![128; 12],
    ));
    let xobj = Dictionary::from_iter([("Im0", Object::Reference(img_id))]);
    let content_id = doc.add_object(Stream::new(
        Dictionary::new(),
        b"q 0 500 200 100 re W n q 200 0 0 100 0 500 cm /Im0 Do Q Q".to_vec(),
    ));
    let page_id = doc.add_object(Dictionary::from_iter([
        ("Type", Object::Name(b"Page".to_vec())),
        (
            "MediaBox",
            Object::Array(vec![0.into(), 0.into(), 400.into(), 700.into()]),
        ),
        (
            "Resources",
            Object::Dictionary(Dictionary::from_iter([(
                "XObject",
                Object::Dictionary(xobj),
            )])),
        ),
        ("Contents", Object::Reference(content_id)),
    ]));
    let pages_id = doc.add_object(Dictionary::from_iter([
        ("Type", Object::Name(b"Pages".to_vec())),
        ("Kids", Object::Array(vec![Object::Reference(page_id)])),
        ("Count", Object::Integer(1)),
    ]));
    let catalog_id = doc.add_object(Dictionary::from_iter([
        ("Type", Object::Name(b"Catalog".to_vec())),
        ("Pages", Object::Reference(pages_id)),
    ]));
    doc.trailer.set("Root", Object::Reference(catalog_id));

    let mut transforms = [ImageTransform {
        original: UserRect {
            x0: 0.0,
            y0: 500.0,
            x1: 200.0,
            y1: 600.0,
        },
        target: UserRect {
            x0: 20.0,
            y0: 200.0,
            x1: 220.0,
            y1: 350.0,
        },
        quarter_turns: 0,
        rotation_deg: 0.0,
        flip_x: false,
        flip_y: false,
        replacement: None,
        layer: woffices_core::ImageLayer::Front,
        matched: false,
    }];
    let count = transform_page_images(&mut doc, page_id, 0, &mut transforms, Path::new("out.pdf"))
        .expect("detached transform ok");
    assert_eq!(count, 1);

    let decoded =
        Content::decode(&doc.get_page_content(page_id).expect("content")).expect("decode");
    let do_count = decoded
        .operations
        .iter()
        .filter(|op| op.operator == "Do")
        .count();
    assert_eq!(do_count, 1, "el Do original recortado debe retirarse");
    // El único `Do` debe quedar a profundidad de pila 1 (fuera del `q ... W n ... Q` original).
    let mut depth = 0_usize;
    let mut ctm_stack = Vec::new();
    let mut ctm = Matrix::IDENTITY;
    let mut found = None;
    for op in &decoded.operations {
        match op.operator.as_str() {
            "q" => {
                depth += 1;
                ctm_stack.push(ctm);
            }
            "Q" => {
                depth = depth.saturating_sub(1);
                if let Some(prev) = ctm_stack.pop() {
                    ctm = prev;
                }
            }
            "cm" => {
                if let Some(m) = matrix_operands(&op.operands, 6) {
                    ctm = ctm.mul(m);
                }
            }
            "Do" => found = Some((depth, ctm.bounds(0.0, 0.0, 1.0, 1.0))),
            _ => {}
        }
    }
    let (do_depth, bounds) = found.expect("Do final presente");
    assert_eq!(do_depth, 1, "debe estar fuera del clip original");
    assert!((bounds.x0 - 20.0).abs() < 0.2 && (bounds.x1 - 220.0).abs() < 0.2);
    assert!((bounds.y0 - 200.0).abs() < 0.2 && (bounds.y1 - 350.0).abs() < 0.2);
}

#[test]
fn transform_page_images_behind_text_splices_before_first_bt_outside_clip() {
    let mut doc = Document::with_version("1.5");
    let img_id = doc.add_object(Stream::new(
        Dictionary::from_iter([
            ("Type", Object::Name(b"XObject".to_vec())),
            ("Subtype", Object::Name(b"Image".to_vec())),
            ("Width", Object::Integer(2)),
            ("Height", Object::Integer(2)),
            ("ColorSpace", Object::Name(b"DeviceRGB".to_vec())),
            ("BitsPerComponent", Object::Integer(8)),
        ]),
        vec![200; 12],
    ));
    let xobj = Dictionary::from_iter([("Im0", Object::Reference(img_id))]);
    let content_id = doc.add_object(Stream::new(
        Dictionary::new(),
        b"q 0 0 400 700 re 1 1 1 rg f Q q 0 500 200 100 re W n q 200 0 0 100 0 500 cm /Im0 Do Q Q q BT 40 260 Td (Encima) Tj ET Q".to_vec(),
    ));
    let page_id = doc.add_object(Dictionary::from_iter([
        ("Type", Object::Name(b"Page".to_vec())),
        (
            "MediaBox",
            Object::Array(vec![0.into(), 0.into(), 400.into(), 700.into()]),
        ),
        (
            "Resources",
            Object::Dictionary(Dictionary::from_iter([(
                "XObject",
                Object::Dictionary(xobj),
            )])),
        ),
        ("Contents", Object::Reference(content_id)),
    ]));
    let pages_id = doc.add_object(Dictionary::from_iter([
        ("Type", Object::Name(b"Pages".to_vec())),
        ("Kids", Object::Array(vec![Object::Reference(page_id)])),
        ("Count", Object::Integer(1)),
    ]));
    let catalog_id = doc.add_object(Dictionary::from_iter([
        ("Type", Object::Name(b"Catalog".to_vec())),
        ("Pages", Object::Reference(pages_id)),
    ]));
    doc.trailer.set("Root", Object::Reference(catalog_id));

    let mut transforms = [ImageTransform {
        original: UserRect {
            x0: 0.0,
            y0: 500.0,
            x1: 200.0,
            y1: 600.0,
        },
        target: UserRect {
            x0: 20.0,
            y0: 200.0,
            x1: 220.0,
            y1: 350.0,
        },
        quarter_turns: 0,
        rotation_deg: 0.0,
        flip_x: false,
        flip_y: false,
        replacement: None,
        layer: woffices_core::ImageLayer::BehindText,
        matched: false,
    }];
    let count = transform_page_images(&mut doc, page_id, 0, &mut transforms, Path::new("out.pdf"))
        .expect("behind text transform ok");
    assert_eq!(count, 1);

    let decoded =
        Content::decode(&doc.get_page_content(page_id).expect("content")).expect("decode");
    let bg_idx = decoded
        .operations
        .iter()
        .position(|op| op.operator == "f")
        .expect("background fill");
    let do_idx = decoded
        .operations
        .iter()
        .position(|op| op.operator == "Do")
        .expect("image Do");
    let bt_idx = decoded
        .operations
        .iter()
        .position(|op| op.operator == "BT")
        .expect("text BT");
    assert!(
        bg_idx < do_idx && do_idx < bt_idx,
        "el orden debe ser fondo < imagen < texto: bg={bg_idx}, do={do_idx}, bt={bt_idx}"
    );
    assert_eq!(
        decoded
            .operations
            .iter()
            .filter(|op| op.operator == "Do")
            .count(),
        1
    );
}
