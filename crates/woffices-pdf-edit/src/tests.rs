use super::*;
use lopdf::{Dictionary, Document, Object, Stream};
use woffices_core::{EditOperation, PdfColor, PdfRect};

fn make_test_pdf_with_content(path: &Path, content: &[u8]) {
    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let font_id = doc.add_object(Dictionary::from_iter(vec![
        ("Type", Object::Name(b"Font".to_vec())),
        ("Subtype", Object::Name(b"Type1".to_vec())),
        ("BaseFont", Object::Name(b"Helvetica".to_vec())),
    ]));
    let resources_id = doc.add_object(Dictionary::from_iter(vec![(
        "Font",
        Object::Dictionary(Dictionary::from_iter(vec![(
            "F1",
            Object::Reference(font_id),
        )])),
    )]));
    let content = Stream::new(Dictionary::new(), content.to_vec());
    let content_id = doc.add_object(content);
    let page_id = doc.add_object(Dictionary::from_iter(vec![
        ("Type", Object::Name(b"Page".to_vec())),
        ("Parent", Object::Reference(pages_id)),
        (
            "MediaBox",
            Object::Array(vec![0.into(), 0.into(), 300.into(), 200.into()]),
        ),
        ("Contents", Object::Reference(content_id)),
        ("Resources", Object::Reference(resources_id)),
    ]));
    let pages = Dictionary::from_iter(vec![
        ("Type", Object::Name(b"Pages".to_vec())),
        ("Kids", Object::Array(vec![Object::Reference(page_id)])),
        ("Count", Object::Integer(1)),
    ]);
    doc.objects.insert(pages_id, Object::Dictionary(pages));
    let catalog_id = doc.add_object(Dictionary::from_iter(vec![
        ("Type", Object::Name(b"Catalog".to_vec())),
        ("Pages", Object::Reference(pages_id)),
    ]));
    doc.trailer.set("Root", Object::Reference(catalog_id));
    doc.save(path).expect("guardar pdf de prueba");
}

fn make_test_pdf(path: &Path) {
    make_test_pdf_with_content(path, b"BT /F1 12 Tf 50 150 Td (Hola) Tj ET");
}

fn output_text(path: &Path) -> String {
    let doc = Document::load(path).expect("cargar salida");
    let page_id = *doc.get_pages().get(&1).expect("página 1");
    let content = doc.get_page_content(page_id).expect("leer contenido");
    String::from_utf8_lossy(&content).into_owned()
}

#[test]
fn applies_overlay_and_writes_new_file() {
    let dir = std::env::temp_dir().join(format!("woffices_edit_{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let source = dir.join("source.pdf");
    let out = dir.join("overlay.pdf");
    make_test_pdf(&source);

    let ops = vec![
        EditOperation::CoverRect {
            page: 0,
            rect: PdfRect::new(50.0, 50.0, 120.0, 20.0),
            color: PdfColor::white(),
            rotation_deg: 0.0,
        },
        EditOperation::AddText {
            page: 0,
            x: 52.0,
            y: 65.0,
            text: "Hola Woffices".to_owned(),
            font_size: 12.0,
            color: PdfColor::black(),
            family: woffices_core::PdfFontFamily::Helvetica,
            bold: false,
            italic: false,
            rotation_deg: 0.0,
        },
    ];

    let report = apply_edits(&source, &out, &ops).expect("debe guardar overlay");
    assert_eq!(report.operations_applied, 2);
    assert!(out.exists());
    let out_bytes = std::fs::read(&out).expect("leer salida");
    assert!(out_bytes.starts_with(b"%PDF"));
    let _ = std::fs::remove_file(&out);
    let _ = std::fs::remove_file(&source);
    let _ = std::fs::remove_dir(&dir);
}

#[test]
fn rejects_empty_operations() {
    let dir = std::env::temp_dir().join(format!("woffices_edit_empty_{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let source = dir.join("source.pdf");
    let out = dir.join("out.pdf");
    make_test_pdf(&source);
    let err = apply_edits(&source, &out, &[]).expect_err("debe fallar");
    assert!(err.to_string().contains("no hay operaciones"));
    let _ = std::fs::remove_file(&source);
    let _ = std::fs::remove_dir(&dir);
}

#[test]
fn inserts_image_overlay() {
    let dir = std::env::temp_dir().join(format!("woffices_edit_img_{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let source = dir.join("source.pdf");
    let out = dir.join("img.pdf");
    make_test_pdf(&source);

    let pixels = vec![
        255_u8, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 0, 128,
    ];
    let ops = vec![EditOperation::InsertImage {
        page: 0,
        rect: PdfRect::new(10.0, 10.0, 40.0, 40.0),
        pixels,
        pixel_width: 2,
        pixel_height: 2,
        rotation_deg: 0.0,
    }];

    let report = apply_edits(&source, &out, &ops).expect("debe insertar imagen");
    assert_eq!(report.operations_applied, 1);
    let out_bytes = std::fs::read(&out).expect("leer salida");
    assert!(out_bytes.starts_with(b"%PDF"));
    let _ = std::fs::remove_file(&out);
    let _ = std::fs::remove_file(&source);
    let _ = std::fs::remove_dir(&dir);
}

#[test]
fn redaction_removes_text_and_leaves_original_untouched() {
    let dir = std::env::temp_dir().join(format!("woffices_redact_text_{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let source = dir.join("source.pdf");
    let out = dir.join("redacted.pdf");
    make_test_pdf_with_content(&source, b"BT /F1 12 Tf 50 150 Td (SECRETO) Tj ET");
    let before = std::fs::read(&source).expect("leer origen");

    let report = apply_edits(
        &source,
        &out,
        &[EditOperation::RedactRect {
            page: 0,
            rect: PdfRect::new(45.0, 38.0, 70.0, 18.0),
        }],
    )
    .expect("debe redactar");

    assert_eq!(report.redactions_applied, 1);
    assert_eq!(std::fs::read(&source).expect("releer origen"), before);
    let content = output_text(&out);
    assert!(
        !content.contains("SECRETO"),
        "contenido filtrado: {content}"
    );

    let _ = std::fs::remove_file(&out);
    let _ = std::fs::remove_file(&source);
    let _ = std::fs::remove_dir(&dir);
}

#[test]
fn redaction_removes_only_covered_glyphs() {
    let dir = std::env::temp_dir().join(format!("woffices_redact_partial_{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let source = dir.join("source.pdf");
    let out = dir.join("partial.pdf");
    make_test_pdf_with_content(&source, b"BT /F1 12 Tf 50 150 Td (SECRETO) Tj ET");

    apply_edits(
        &source,
        &out,
        &[EditOperation::RedactRect {
            page: 0,
            rect: PdfRect::new(50.0, 38.0, 23.3, 18.0),
        }],
    )
    .expect("debe redactar parte del texto");

    let content = output_text(&out);
    assert!(
        !content.contains("SECRETO"),
        "contenido filtrado: {content}"
    );
    assert!(content.contains("RETO"), "texto visible perdido: {content}");

    let _ = std::fs::remove_file(&out);
    let _ = std::fs::remove_file(&source);
    let _ = std::fs::remove_dir(&dir);
}

#[test]
fn redaction_rejects_partially_covered_image() {
    let dir = std::env::temp_dir().join(format!(
        "woffices_redact_partial_img_{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let source = dir.join("source.pdf");
    let out = dir.join("partial.pdf");

    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let image_id = doc.add_object(Stream::new(
        Dictionary::from_iter(vec![
            ("Type", Object::Name(b"XObject".to_vec())),
            ("Subtype", Object::Name(b"Image".to_vec())),
            ("Width", Object::Integer(1)),
            ("Height", Object::Integer(1)),
            ("ColorSpace", Object::Name(b"DeviceRGB".to_vec())),
            ("BitsPerComponent", Object::Integer(8)),
        ]),
        vec![0, 0, 0],
    ));
    let resources_id = doc.add_object(Dictionary::from_iter(vec![(
        "XObject",
        Object::Dictionary(Dictionary::from_iter(vec![(
            "Im1",
            Object::Reference(image_id),
        )])),
    )]));
    let content_id = doc.add_object(Stream::new(
        Dictionary::new(),
        b"q 10 0 0 10 20 30 cm /Im1 Do Q".to_vec(),
    ));
    let page_id = doc.add_object(Dictionary::from_iter(vec![
        ("Type", Object::Name(b"Page".to_vec())),
        ("Parent", Object::Reference(pages_id)),
        (
            "MediaBox",
            Object::Array(vec![0.into(), 0.into(), 300.into(), 200.into()]),
        ),
        ("Contents", Object::Reference(content_id)),
        ("Resources", Object::Reference(resources_id)),
    ]));
    let pages = Dictionary::from_iter(vec![
        ("Type", Object::Name(b"Pages".to_vec())),
        ("Kids", Object::Array(vec![Object::Reference(page_id)])),
        ("Count", Object::Integer(1)),
    ]);
    doc.objects.insert(pages_id, Object::Dictionary(pages));
    let catalog_id = doc.add_object(Dictionary::from_iter(vec![
        ("Type", Object::Name(b"Catalog".to_vec())),
        ("Pages", Object::Reference(pages_id)),
    ]));
    doc.trailer.set("Root", Object::Reference(catalog_id));
    doc.save(&source).expect("guardar pdf con imagen");

    let err = apply_edits(
        &source,
        &out,
        &[EditOperation::RedactRect {
            page: 0,
            // Cubre solo una parte de la imagen: debe fallar, no guardar.
            rect: PdfRect::new(20.0, 158.0, 4.0, 12.0),
        }],
    )
    .expect_err("debe rechazar imagen parcial");

    assert!(
        err.to_string().contains("imagen parcialmente cubierta"),
        "error inesperado: {err}"
    );
    assert!(!out.exists(), "no debe escribir copia insegura");

    let _ = std::fs::remove_file(&out);
    let _ = std::fs::remove_file(&source);
    let _ = std::fs::remove_dir(&dir);
}

#[test]
fn redaction_removes_image_and_blanked_xobject() {
    let dir = std::env::temp_dir().join(format!("woffices_redact_img_{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let source = dir.join("source.pdf");
    let out = dir.join("img.pdf");

    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let image_id = doc.add_object(Stream::new(
        Dictionary::from_iter(vec![
            ("Type", Object::Name(b"XObject".to_vec())),
            ("Subtype", Object::Name(b"Image".to_vec())),
            ("Width", Object::Integer(1)),
            ("Height", Object::Integer(1)),
            ("ColorSpace", Object::Name(b"DeviceRGB".to_vec())),
            ("BitsPerComponent", Object::Integer(8)),
        ]),
        vec![0, 0, 0],
    ));
    let resources_id = doc.add_object(Dictionary::from_iter(vec![(
        "XObject",
        Object::Dictionary(Dictionary::from_iter(vec![(
            "Im1",
            Object::Reference(image_id),
        )])),
    )]));
    let content_id = doc.add_object(Stream::new(
        Dictionary::new(),
        b"q 10 0 0 10 20 30 cm /Im1 Do Q".to_vec(),
    ));
    let page_id = doc.add_object(Dictionary::from_iter(vec![
        ("Type", Object::Name(b"Page".to_vec())),
        ("Parent", Object::Reference(pages_id)),
        (
            "MediaBox",
            Object::Array(vec![0.into(), 0.into(), 300.into(), 200.into()]),
        ),
        ("Contents", Object::Reference(content_id)),
        ("Resources", Object::Reference(resources_id)),
    ]));
    let pages = Dictionary::from_iter(vec![
        ("Type", Object::Name(b"Pages".to_vec())),
        ("Kids", Object::Array(vec![Object::Reference(page_id)])),
        ("Count", Object::Integer(1)),
    ]);
    doc.objects.insert(pages_id, Object::Dictionary(pages));
    let catalog_id = doc.add_object(Dictionary::from_iter(vec![
        ("Type", Object::Name(b"Catalog".to_vec())),
        ("Pages", Object::Reference(pages_id)),
    ]));
    doc.trailer.set("Root", Object::Reference(catalog_id));
    doc.save(&source).expect("guardar pdf con imagen");

    apply_edits(
        &source,
        &out,
        &[EditOperation::RedactRect {
            page: 0,
            rect: PdfRect::new(20.0, 158.0, 10.0, 12.0),
        }],
    )
    .expect("debe redactar imagen");

    let content = output_text(&out);
    assert!(!content.contains("/Im1"), "imagen no eliminada: {content}");
    let result = Document::load(&out).expect("cargar salida");
    let blank = result
        .get_object(image_id)
        .and_then(Object::as_stream)
        .expect("XObject conservado");
    assert_eq!(blank.content, vec![255, 255, 255]);

    let _ = std::fs::remove_file(&out);
    let _ = std::fs::remove_file(&source);
    let _ = std::fs::remove_dir(&dir);
}

#[test]
fn unique_resource_names_do_not_collide_with_existing_f1_or_im1() {
    let dir = std::env::temp_dir().join(format!("woffices_edit_uniq_{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let source = dir.join("source.pdf");
    let out = dir.join("out.pdf");

    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let orig_font_id = doc.add_object(Dictionary::from_iter(vec![
        ("Type", Object::Name(b"Font".to_vec())),
        ("Subtype", Object::Name(b"Type0".to_vec())),
        ("BaseFont", Object::Name(b"CustomSubset".to_vec())),
    ]));
    let orig_img_id = doc.add_object(Stream::new(
        Dictionary::from_iter(vec![
            ("Type", Object::Name(b"XObject".to_vec())),
            ("Subtype", Object::Name(b"Image".to_vec())),
            ("Width", Object::Integer(1)),
            ("Height", Object::Integer(1)),
            ("ColorSpace", Object::Name(b"DeviceRGB".to_vec())),
            ("BitsPerComponent", Object::Integer(8)),
        ]),
        vec![1, 2, 3],
    ));
    let resources_id = doc.add_object(Dictionary::from_iter(vec![
        (
            "Font",
            Object::Dictionary(Dictionary::from_iter(vec![(
                "F1",
                Object::Reference(orig_font_id),
            )])),
        ),
        (
            "XObject",
            Object::Dictionary(Dictionary::from_iter(vec![(
                "Im1",
                Object::Reference(orig_img_id),
            )])),
        ),
    ]));
    let content_id = doc.add_object(Stream::new(Dictionary::new(), Vec::new()));
    let page_id = doc.add_object(Dictionary::from_iter(vec![
        ("Type", Object::Name(b"Page".to_vec())),
        ("Parent", Object::Reference(pages_id)),
        (
            "MediaBox",
            Object::Array(vec![0.into(), 0.into(), 300.into(), 200.into()]),
        ),
        ("Contents", Object::Reference(content_id)),
        ("Resources", Object::Reference(resources_id)),
    ]));
    doc.objects.insert(
        pages_id,
        Object::Dictionary(Dictionary::from_iter(vec![
            ("Type", Object::Name(b"Pages".to_vec())),
            ("Kids", Object::Array(vec![Object::Reference(page_id)])),
            ("Count", Object::Integer(1)),
        ])),
    );
    let catalog_id = doc.add_object(Dictionary::from_iter(vec![
        ("Type", Object::Name(b"Catalog".to_vec())),
        ("Pages", Object::Reference(pages_id)),
    ]));
    doc.trailer.set("Root", Object::Reference(catalog_id));
    doc.save(&source).expect("guardar origen");

    let ops = vec![
        EditOperation::AddText {
            page: 0,
            x: 20.0,
            y: 40.0,
            text: "Nuevo".to_owned(),
            font_size: 12.0,
            color: PdfColor::black(),
            family: woffices_core::PdfFontFamily::Helvetica,
            bold: false,
            italic: false,
            rotation_deg: 0.0,
        },
        EditOperation::InsertImage {
            page: 0,
            rect: PdfRect::new(10.0, 10.0, 20.0, 20.0),
            pixels: vec![255, 0, 0, 255],
            pixel_width: 1,
            pixel_height: 1,
            rotation_deg: 0.0,
        },
    ];
    apply_edits(&source, &out, &ops).expect("debe aplicar sin colisión");

    let result = Document::load(&out).expect("cargar salida");
    let p_id = *result.get_pages().get(&1).expect("página 1");
    let res_id = result
        .get_object(p_id)
        .and_then(Object::as_dict)
        .and_then(|d| d.get(b"Resources"))
        .and_then(Object::as_reference)
        .expect("Resources ref");
    let res = result
        .get_object(res_id)
        .and_then(Object::as_dict)
        .expect("Resources dict");
    let font_ref = res
        .get(b"Font")
        .and_then(Object::as_reference)
        .expect("Font ref");
    let fonts = result
        .get_object(font_ref)
        .and_then(Object::as_dict)
        .expect("Font dict");
    assert_eq!(
        fonts.get(b"F1").and_then(Object::as_reference).ok(),
        Some(orig_font_id)
    );
    assert!(fonts.has(b"WoffF0"));

    let xobj_ref = res
        .get(b"XObject")
        .and_then(Object::as_reference)
        .expect("XObject ref");
    let xobjs = result
        .get_object(xobj_ref)
        .and_then(Object::as_dict)
        .expect("XObject dict");
    assert_eq!(
        xobjs.get(b"Im1").and_then(Object::as_reference).ok(),
        Some(orig_img_id)
    );
    assert!(xobjs.has(b"WoffIm0"));

    let _ = std::fs::remove_file(&out);
    let _ = std::fs::remove_file(&source);
    let _ = std::fs::remove_dir(&dir);
}

#[test]
fn rotated_page_and_shifted_mediabox_apply_to_overlays() {
    let box_90 = PageBox {
        llx: 10.0,
        lly: 20.0,
        width: 200.0,
        height: 300.0,
        rotation: 90,
    };
    let tm = box_90.text_matrix(30.0, 40.0);
    assert_eq!(tm, [0.0, 1.0, -1.0, 0.0, 50.0, 50.0]);
}

#[test]
fn winansi_encoding_preserves_spanish_punctuation_and_euro() {
    let encoded = encode_pdf_text("€ “hola” — 100%");
    assert_eq!(encoded[0], 0x80);
    assert_eq!(encoded[2], 0x93);
    assert_eq!(encoded[7], 0x94);
    assert_eq!(encoded[9], 0x97);
}

#[test]
fn redaction_rejects_type0_cid_fonts_explicitly() {
    let dir = std::env::temp_dir().join(format!("woffices_redact_type0_{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let source = dir.join("source.pdf");
    let out = dir.join("out.pdf");

    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let font_id = doc.add_object(Dictionary::from_iter(vec![
        ("Type", Object::Name(b"Font".to_vec())),
        ("Subtype", Object::Name(b"Type0".to_vec())),
        ("BaseFont", Object::Name(b"CIDFont".to_vec())),
    ]));
    let resources_id = doc.add_object(Dictionary::from_iter(vec![(
        "Font",
        Object::Dictionary(Dictionary::from_iter(vec![(
            "F1",
            Object::Reference(font_id),
        )])),
    )]));
    let content_id = doc.add_object(Stream::new(
        Dictionary::new(),
        b"BT /F1 12 Tf 50 150 Td <0041> Tj ET".to_vec(),
    ));
    let page_id = doc.add_object(Dictionary::from_iter(vec![
        ("Type", Object::Name(b"Page".to_vec())),
        ("Parent", Object::Reference(pages_id)),
        (
            "MediaBox",
            Object::Array(vec![0.into(), 0.into(), 300.into(), 200.into()]),
        ),
        ("Contents", Object::Reference(content_id)),
        ("Resources", Object::Reference(resources_id)),
    ]));
    doc.objects.insert(
        pages_id,
        Object::Dictionary(Dictionary::from_iter(vec![
            ("Type", Object::Name(b"Pages".to_vec())),
            ("Kids", Object::Array(vec![Object::Reference(page_id)])),
            ("Count", Object::Integer(1)),
        ])),
    );
    let catalog_id = doc.add_object(Dictionary::from_iter(vec![
        ("Type", Object::Name(b"Catalog".to_vec())),
        ("Pages", Object::Reference(pages_id)),
    ]));
    doc.trailer.set("Root", Object::Reference(catalog_id));
    doc.save(&source).expect("guardar origen");

    let err = apply_edits(
        &source,
        &out,
        &[EditOperation::RedactRect {
            page: 0,
            rect: PdfRect::new(40.0, 30.0, 60.0, 30.0),
        }],
    )
    .expect_err("debe rechazar Type0");
    assert!(err.to_string().contains("Type0/CID"), "error: {err}");
    assert!(!out.exists());

    let _ = std::fs::remove_file(&out);
    let _ = std::fs::remove_file(&source);
    let _ = std::fs::remove_dir(&dir);
}

#[test]
fn replace_text_rewrites_tj_and_preserves_font() {
    let dir = std::env::temp_dir().join(format!("woffices_replace_text_{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let source = dir.join("source.pdf");
    let out = dir.join("out.pdf");

    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let font_id = doc.add_object(Dictionary::from_iter(vec![
        ("Type", Object::Name(b"Font".to_vec())),
        ("Subtype", Object::Name(b"Type1".to_vec())),
        ("BaseFont", Object::Name(b"Helvetica".to_vec())),
    ]));
    let resources_id = doc.add_object(Dictionary::from_iter(vec![(
        "Font",
        Object::Dictionary(Dictionary::from_iter(vec![(
            "F1",
            Object::Reference(font_id),
        )])),
    )]));
    let content_id = doc.add_object(Stream::new(
        Dictionary::new(),
        b"BT /F1 12 Tf 50 150 Td (Hola mundo) Tj ET".to_vec(),
    ));
    let page_id = doc.add_object(Dictionary::from_iter(vec![
        ("Type", Object::Name(b"Page".to_vec())),
        ("Parent", Object::Reference(pages_id)),
        (
            "MediaBox",
            Object::Array(vec![
                Object::Integer(0),
                Object::Integer(0),
                Object::Integer(200),
                Object::Integer(200),
            ]),
        ),
        ("Resources", Object::Reference(resources_id)),
        ("Contents", Object::Reference(content_id)),
    ]));
    doc.objects.insert(
        pages_id,
        Object::Dictionary(Dictionary::from_iter(vec![
            ("Type", Object::Name(b"Pages".to_vec())),
            ("Kids", Object::Array(vec![Object::Reference(page_id)])),
            ("Count", Object::Integer(1)),
        ])),
    );
    let catalog_id = doc.add_object(Dictionary::from_iter(vec![
        ("Type", Object::Name(b"Catalog".to_vec())),
        ("Pages", Object::Reference(pages_id)),
    ]));
    doc.trailer.set("Root", Object::Reference(catalog_id));
    doc.save(&source).expect("guardar origen");

    let report = apply_edits(
        &source,
        &out,
        &[EditOperation::ReplaceText {
            page: 0,
            rect: PdfRect::new(45.0, 38.0, 90.0, 18.0),
            original: "mundo".to_owned(),
            replacement: "Woffices".to_owned(),
        }],
    )
    .expect("debe reemplazar el texto nativo");

    assert_eq!(report.operations_applied, 1);
    let edited = Document::load(&out).expect("leer pdf editado");
    let page_id = *edited.get_pages().values().next().expect("primera página");
    let content = edited
        .get_page_content(page_id)
        .expect("leer contenido editado");
    let text = String::from_utf8_lossy(&content);
    assert!(text.contains("(Hola Woffices) Tj"), "content: {text}");
    assert!(text.contains("/F1 12 Tf"), "content: {text}");

    let _ = std::fs::remove_file(&out);
    let _ = std::fs::remove_file(&source);
    let _ = std::fs::remove_dir(&dir);
}

#[test]
fn applies_styled_multiline_add_text_with_standard_fonts() {
    let dir = std::env::temp_dir().join(format!("woffices_styled_text_{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let source = dir.join("source.pdf");
    let out = dir.join("out.pdf");
    make_test_pdf(&source);

    let ops = vec![
        EditOperation::AddText {
            page: 0,
            x: 40.0,
            y: 50.0,
            text: "Linea 1\n\nLinea 3".to_owned(),
            font_size: 10.0,
            color: PdfColor::black(),
            family: woffices_core::PdfFontFamily::Times,
            bold: true,
            italic: false,
            rotation_deg: 0.0,
        },
        EditOperation::AddText {
            page: 0,
            x: 40.0,
            y: 120.0,
            text: "Codigo".to_owned(),
            font_size: 11.0,
            color: PdfColor::black(),
            family: woffices_core::PdfFontFamily::Courier,
            bold: false,
            italic: true,
            rotation_deg: 0.0,
        },
    ];

    let report = apply_edits(&source, &out, &ops).expect("guardar texto con estilo");
    assert_eq!(report.operations_applied, 2);

    let edited = Document::load(&out).expect("leer pdf editado");
    let page_id = *edited.get_pages().values().next().expect("primera página");
    let content = edited
        .get_page_content(page_id)
        .expect("leer contenido editado");
    let text = String::from_utf8_lossy(&content);
    assert!(text.contains("(Linea 1) Tj"), "content: {text}");
    assert!(text.contains("(Linea 3) Tj"), "content: {text}");
    assert!(text.contains("(Codigo) Tj"), "content: {text}");
    let decoded = Content::decode(&content).expect("decodificar contenido");
    let bt_count = decoded
        .operations
        .iter()
        .filter(|op| op.operator == "BT")
        .count();
    // 1 bloque original (`Hola`) + 3 líneas añadidas (`Linea 1`, `Linea 3`, `Codigo`).
    assert_eq!(bt_count, 4, "content: {text}");
    let tm_ys: Vec<f32> = decoded
        .operations
        .iter()
        .filter(|op| op.operator == "Tm")
        .filter_map(|op| op.operands.get(5)?.as_float().ok())
        .collect();
    assert_eq!(tm_ys.len(), 3, "tm_ys: {tm_ys:?}");
    assert!(
        ((tm_ys[0] - tm_ys[1]) - 24.0).abs() < 0.01,
        "salto de línea doble esperado (24 pt): {tm_ys:?}"
    );
    assert!(
        (tm_ys[2] - 80.0).abs() < 0.01,
        "posición Y esperada para tercera línea: {tm_ys:?}"
    );

    let res_obj = edited
        .get_dictionary(page_id)
        .expect("diccionario de página")
        .get(b"Resources")
        .expect("entrada Resources");
    let res = edited
        .dereference(res_obj)
        .expect("deref Resources")
        .1
        .as_dict()
        .expect("diccionario de recursos");
    let font_obj = res.get(b"Font").expect("subdiccionario Font");
    let fonts = edited
        .dereference(font_obj)
        .expect("deref Font")
        .1
        .as_dict()
        .expect("Font dict");
    let base_fonts: Vec<String> = fonts
        .iter()
        .filter_map(|(_, obj)| edited.dereference(obj).ok())
        .filter_map(|(_, obj)| obj.as_dict().ok())
        .filter_map(|d| d.get(b"BaseFont").ok())
        .filter_map(|bf| bf.as_name().ok())
        .map(|n| String::from_utf8_lossy(n).into_owned())
        .collect();
    assert!(
        base_fonts.iter().any(|f| f == "Times-Bold"),
        "fonts: {base_fonts:?}"
    );
    assert!(
        base_fonts.iter().any(|f| f == "Courier-Oblique"),
        "fonts: {base_fonts:?}"
    );

    let _ = std::fs::remove_file(&out);
    let _ = std::fs::remove_file(&source);
    let _ = std::fs::remove_dir(&dir);
}

#[test]
fn save_strips_stale_prev_and_xrefstm_so_output_reloads() {
    let dir = std::env::temp_dir().join(format!("woffices_stale_prev_{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let source = dir.join("source.pdf");
    let out1 = dir.join("edit1.pdf");
    let out2 = dir.join("edit2.pdf");
    make_test_pdf(&source);

    // Verifica el helper directamente con claves obsoletas de trailer/XRef.
    let mut trailer = Dictionary::from_iter(vec![
        ("Size", Object::Integer(10)),
        ("Root", Object::Reference((1, 0))),
        ("Prev", Object::Integer(12345)),
        ("XRefStm", Object::Integer(6789)),
        ("Type", Object::Name(b"XRef".to_vec())),
        ("W", Object::Array(vec![1.into(), 4.into(), 2.into()])),
        ("Index", Object::Array(vec![0.into(), 10.into()])),
        ("Length", Object::Integer(42)),
    ]);
    strip_stale_trailer_keys(&mut trailer);
    assert!(!trailer.has(b"Prev"));
    assert!(!trailer.has(b"XRefStm"));
    assert!(!trailer.has(b"Type"));
    assert!(!trailer.has(b"W"));
    assert!(!trailer.has(b"Index"));
    assert!(!trailer.has(b"Length"));
    assert!(trailer.has(b"Root"));

    // Comprobación real: carga un PDF incremental con `/Prev`, guarda `edit1.pdf`
    // y vuelve a editarlo en `edit2.pdf` sin `Invalid file trailer`.
    let op = EditOperation::AddText {
        page: 0,
        x: 20.0,
        y: 30.0,
        text: "Primera".to_owned(),
        font_size: 10.0,
        color: PdfColor::black(),
        family: woffices_core::PdfFontFamily::Helvetica,
        bold: false,
        italic: false,
        rotation_deg: 0.0,
    };
    let mut clean_src = Document::with_version("1.5");
    let pages_id = clean_src.new_object_id();
    let content_id = clean_src.add_object(Stream::new(
        Dictionary::new(),
        b"BT /F1 12 Tf 50 150 Td (Hola) Tj ET".to_vec(),
    ));
    let font_id = clean_src.add_object(Dictionary::from_iter(vec![
        ("Type", Object::Name(b"Font".to_vec())),
        ("Subtype", Object::Name(b"Type1".to_vec())),
        ("BaseFont", Object::Name(b"Helvetica".to_vec())),
    ]));
    let resources_id = clean_src.add_object(Dictionary::from_iter(vec![(
        "Font",
        Object::Dictionary(Dictionary::from_iter(vec![(
            "F1",
            Object::Reference(font_id),
        )])),
    )]));
    let page_id = clean_src.add_object(Dictionary::from_iter(vec![
        ("Type", Object::Name(b"Page".to_vec())),
        ("Parent", Object::Reference(pages_id)),
        (
            "MediaBox",
            Object::Array(vec![0.into(), 0.into(), 200.into(), 200.into()]),
        ),
        ("Resources", Object::Reference(resources_id)),
        ("Contents", Object::Reference(content_id)),
    ]));
    clean_src.objects.insert(
        pages_id,
        Object::Dictionary(Dictionary::from_iter(vec![
            ("Type", Object::Name(b"Pages".to_vec())),
            ("Kids", Object::Array(vec![Object::Reference(page_id)])),
            ("Count", Object::Integer(1)),
        ])),
    );
    let catalog_id = clean_src.add_object(Dictionary::from_iter(vec![
        ("Type", Object::Name(b"Catalog".to_vec())),
        ("Pages", Object::Reference(pages_id)),
    ]));
    clean_src.trailer.set("Root", Object::Reference(catalog_id));
    clean_src.save(&source).expect("guardar fuente");

    // Añade una actualización incremental válida (offset exacto del primer xref).
    let mut inc = std::fs::read(&source).expect("leer fuente");
    let first_xref = String::from_utf8_lossy(&inc)
        .lines()
        .skip_while(|l| *l != "startxref")
        .nth(1)
        .expect("startxref")
        .trim()
        .parse::<usize>()
        .expect("offset");
    let trailer_block = format!(
        "\nxref\n0 0\ntrailer\n<</Size {} /Root {} 0 R /Prev {}>>\nstartxref\n{}\n%%EOF\n",
        clean_src.max_id + 1,
        catalog_id.0,
        first_xref,
        inc.len() + 1
    );
    inc.extend_from_slice(trailer_block.as_bytes());
    std::fs::write(&source, &inc).expect("escribir fuente incremental");

    apply_edits(&source, &out1, std::slice::from_ref(&op)).expect("primera edición");
    let saved = Document::load(&out1).expect("releer primera edición");
    assert!(!saved.trailer.has(b"Prev"), "no debe conservar /Prev");

    apply_edits(&out1, &out2, &[op]).expect("segunda edición encadenada");
    assert!(Document::load(&out2).is_ok());

    let _ = std::fs::remove_file(&out2);
    let _ = std::fs::remove_file(&out1);
    let _ = std::fs::remove_file(&source);
    let _ = std::fs::remove_dir(&dir);
}

#[test]
fn preview_doc_cache_renders_bytes_in_memory_without_touching_source() {
    let dir = std::env::temp_dir().join(format!("woffices_preview_cache_{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let source = dir.join("source.pdf");
    make_test_pdf(&source);
    let orig_bytes = std::fs::read(&source).expect("orig");

    let mut cache = PreviewDocCache::new();
    let ops = vec![EditOperation::AddText {
        page: 0,
        x: 30.0,
        y: 40.0,
        text: "Vista previa".to_owned(),
        font_size: 12.0,
        color: PdfColor::black(),
        family: woffices_core::PdfFontFamily::Helvetica,
        bold: false,
        italic: false,
        rotation_deg: 0.0,
    }];
    let first = cache
        .render_page_to_bytes(&source, 0, &ops)
        .expect("primera vista previa");
    assert!(first.starts_with(b"%PDF"));
    assert!(
        String::from_utf8_lossy(&first).contains("Vista previa"),
        "debe contener texto de vista previa"
    );
    let second = cache
        .render_page_to_bytes(&source, 0, &ops)
        .expect("segunda vista previa desde caché");
    assert_eq!(first, second);
    assert_eq!(std::fs::read(&source).expect("orig intacto"), orig_bytes);

    let _ = std::fs::remove_file(&source);
    let _ = std::fs::remove_dir(&dir);
}

#[test]
fn applies_textbox_with_origin_cover_reflow_and_alignment() {
    let dir = std::env::temp_dir().join(format!("woffices_textbox_{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let source = dir.join("source.pdf");
    let out = dir.join("out.pdf");
    make_test_pdf(&source);

    let op = EditOperation::TextBox(woffices_core::TextBoxEdit {
        page: 0,
        original_rect: Some(PdfRect::new(20.0, 20.0, 120.0, 24.0)),
        bg_color: PdfColor::white(),
        rect: PdfRect::new(60.0, 40.0, 100.0, 60.0),
        text: "Una prueba de texto que se ajusta dentro del cuadro.".to_owned(),
        spans: Vec::new(),
        font_size: 10.0,
        line_height: 1.5,
        first_line_indent: 8.0,
        align: woffices_core::PdfTextAlign::Center,
        color: PdfColor::black(),
        family: woffices_core::PdfFontFamily::Helvetica,
        bold: false,
        italic: false,
        underline: false,
        strikethrough: false,
        script: woffices_core::PdfTextScript::Normal,
        letter_spacing: 0.0,
        font_hint: None,
        preserve_original_font: false,
        source_font_name: None,
        rotation_deg: 0.0,
    });
    let report = apply_edits(&source, &out, &[op]).expect("guardar textbox");
    assert_eq!(report.operations_applied, 1);

    let edited = Document::load(&out).expect("cargar salida");
    let page_id = *edited.get_pages().values().next().expect("página");
    let content = edited.get_page_content(page_id).expect("contenido");
    let decoded = Content::decode(&content).expect("decode");
    let fill_count = decoded
        .operations
        .iter()
        .filter(|op| op.operator == "f")
        .count();
    assert_eq!(fill_count, 1, "debe cubrir el área original sin borde");
    let tm_count = decoded
        .operations
        .iter()
        .filter(|op| op.operator == "Tm")
        .count();
    assert!(tm_count >= 2, "debe partir el texto en varias líneas");

    let _ = std::fs::remove_file(&out);
    let _ = std::fs::remove_file(&source);
    let _ = std::fs::remove_dir(&dir);
}

#[test]
fn overlay_isolates_unwrapped_negative_scale_ctm_from_chrome_pdf() {
    let dir = std::env::temp_dir().join(format!("woffices_chrome_ctm_{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let source = dir.join("source.pdf");
    let out = dir.join("out.pdf");
    // Reproduce el patrón real de Chrome/Skia: CTM escalada y con Y invertida fuera de `q/Q`.
    make_test_pdf_with_content(
        &source,
        b".24 0 0 -.24 0 841.92 cm q BT /F1 40 Tf 200 400 Td (Caso) Tj ET Q",
    );

    let op = EditOperation::TextBox(woffices_core::TextBoxEdit {
        page: 0,
        original_rect: Some(PdfRect::new(50.0, 90.0, 60.0, 14.0)),
        bg_color: PdfColor::white(),
        rect: PdfRect::new(50.0, 90.0, 80.0, 16.0),
        text: "MIKASA".to_owned(),
        spans: Vec::new(),
        font_size: 11.0,
        line_height: 1.25,
        first_line_indent: 0.0,
        align: woffices_core::PdfTextAlign::Left,
        color: PdfColor::black(),
        family: woffices_core::PdfFontFamily::Helvetica,
        bold: false,
        italic: false,
        underline: false,
        strikethrough: false,
        script: woffices_core::PdfTextScript::Normal,
        letter_spacing: 0.0,
        font_hint: None,
        preserve_original_font: false,
        source_font_name: None,
        rotation_deg: 0.0,
    });
    apply_edits(&source, &out, &[op]).expect("aplicar overlay");

    let edited = Document::load(&out).expect("cargar salida");
    let page_id = *edited.get_pages().values().next().expect("página");
    let content = edited.get_page_content(page_id).expect("contenido");
    let decoded = Content::decode(&content).expect("decodificar");
    let mut depth = 0_i32;
    let mut mikasa_depth = None;
    for (idx, op) in decoded.operations.iter().enumerate() {
        match op.operator.as_str() {
            "q" => depth += 1,
            "Q" => depth -= 1,
            "Tj" => {
                if let Some(Object::String(bytes, _)) = op.operands.first()
                    && bytes == b"MIKASA"
                {
                    mikasa_depth = Some((idx, depth));
                }
            }
            _ => {}
        }
    }
    // `MIKASA` debe dibujarse en profundidad 1 (solo nuestro propio `q`, fuera del `cm` original).
    assert_eq!(
        mikasa_depth.map(|(_, d)| d),
        Some(1),
        "ops: {:?}",
        decoded.operations
    );
    assert_eq!(depth, 0, "el balance final q/Q debe ser 0");

    let _ = std::fs::remove_file(&out);
    let _ = std::fs::remove_file(&source);
    let _ = std::fs::remove_dir(&dir);
}

#[test]
fn textbox_truly_removes_type3_chrome_glyphs_without_white_cover() {
    let dir = std::env::temp_dir().join(format!("woffices_type3_tb_{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let source = dir.join("source.pdf");
    let out = dir.join("out.pdf");

    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let mut widths = vec![Object::Integer(1024); 128];
    widths[b' ' as usize] = Object::Integer(569);
    let font_id = doc.add_object(Dictionary::from_iter(vec![
        ("Type", Object::Name(b"Font".to_vec())),
        ("Subtype", Object::Name(b"Type3".to_vec())),
        (
            "FontMatrix",
            Object::Array(vec![
                Object::Real(0.000_488_281_25),
                0.into(),
                0.into(),
                Object::Real(-0.000_488_281_25),
                0.into(),
                0.into(),
            ]),
        ),
        ("FirstChar", 0.into()),
        ("LastChar", 127.into()),
        ("Widths", Object::Array(widths)),
    ]));
    let resources_id = doc.add_object(Dictionary::from_iter(vec![(
        "Font",
        Object::Dictionary(Dictionary::from_iter(vec![(
            "F7",
            Object::Reference(font_id),
        )])),
    )]));
    // Replica exactamente la jerarquía de `cm` + `1 0 0 -1` de Chrome/Skia (`Clase 5`).
    let stream = b".24 0 0 -.24 0 841.92 cm q 3.125 0 0 3.125 0 0 cm BT /F7 14.66 Tf 1 0 0 -1 68 200 Tm (Planificacion) Tj 120 0 Td (Operativa) Tj ET Q";
    let content_id = doc.add_object(Stream::new(Dictionary::new(), stream.to_vec()));
    let page_id = doc.add_object(Dictionary::from_iter(vec![
        ("Type", Object::Name(b"Page".to_vec())),
        ("Parent", Object::Reference(pages_id)),
        (
            "MediaBox",
            Object::Array(vec![0.into(), 0.into(), 595.into(), Object::Real(841.92)]),
        ),
        ("Resources", Object::Reference(resources_id)),
        ("Contents", Object::Reference(content_id)),
    ]));
    doc.objects.insert(
        pages_id,
        Object::Dictionary(Dictionary::from_iter(vec![
            ("Type", Object::Name(b"Pages".to_vec())),
            ("Kids", Object::Array(vec![Object::Reference(page_id)])),
            ("Count", Object::Integer(1)),
        ])),
    );
    let catalog_id = doc.add_object(Dictionary::from_iter(vec![
        ("Type", Object::Name(b"Catalog".to_vec())),
        ("Pages", Object::Reference(pages_id)),
    ]));
    doc.trailer.set("Root", Object::Reference(catalog_id));
    doc.save(&source).expect("guardar fuente type3");

    // En espacio de usuario: x = 0.75 * 68 = 51, y_user = 841.92 - 0.75 * 200 = 691.92
    // => top_y = 841.92 - 691.92 = 150.
    let op = EditOperation::TextBox(woffices_core::TextBoxEdit {
        page: 0,
        original_rect: Some(PdfRect::new(49.0, 138.0, 75.0, 18.0)),
        bg_color: PdfColor::white(),
        rect: PdfRect::new(49.0, 138.0, 90.0, 18.0),
        text: "EDICION SI".to_owned(),
        spans: Vec::new(),
        font_size: 11.0,
        line_height: 1.25,
        first_line_indent: 0.0,
        align: woffices_core::PdfTextAlign::Left,
        color: PdfColor::black(),
        family: woffices_core::PdfFontFamily::Helvetica,
        bold: false,
        italic: false,
        underline: false,
        strikethrough: false,
        script: woffices_core::PdfTextScript::Normal,
        letter_spacing: 0.0,
        font_hint: None,
        preserve_original_font: false,
        source_font_name: None,
        rotation_deg: 0.0,
    });
    apply_edits(&source, &out, &[op]).expect("reemplazar glifos Type3");

    let raw = std::fs::read(&out).expect("leer salida");
    let text = String::from_utf8_lossy(&raw);
    assert!(
        !text.contains("Planificacion"),
        "el texto original debe desaparecer del PDF: {text}"
    );
    assert!(
        text.contains("Operativa"),
        "el texto vecino debe conservarse intacto: {text}"
    );
    assert!(text.contains("(EDICION SI) Tj"), "falta EDICION SI: {text}");
    let edited = Document::load(&out).expect("cargar salida");
    let p_id = *edited.get_pages().values().next().expect("página");
    let decoded =
        Content::decode(&edited.get_page_content(p_id).expect("content")).expect("decode");
    let fills = decoded
        .operations
        .iter()
        .filter(|op| op.operator == "f")
        .count();
    assert_eq!(
        fills, 0,
        "no debe tapar con rectángulo blanco si ya borró los glifos"
    );

    let _ = std::fs::remove_file(&out);
    let _ = std::fs::remove_file(&source);
    let _ = std::fs::remove_dir(&dir);
}

#[test]
fn preview_doc_cache_extracts_single_page_from_multipage_pdf() {
    let dir = std::env::temp_dir().join(format!("woffices-preview-single-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let source = dir.join("many.pdf");

    let mut doc = Document::with_version("1.4");
    let pages_id = doc.new_object_id();
    let font_id = doc.add_object(Dictionary::from_iter([
        ("Type", Object::Name(b"Font".to_vec())),
        ("Subtype", Object::Name(b"Type1".to_vec())),
        ("BaseFont", Object::Name(b"Helvetica".to_vec())),
    ]));
    let mut kids = Vec::new();
    for idx in 0..20 {
        let stream = format!("BT /F1 12 Tf 40 150 Td (Pagina {idx}) Tj ET").into_bytes();
        let content_id = doc.add_object(Stream::new(Dictionary::new(), stream));
        let resources = Dictionary::from_iter([(
            "Font",
            Object::Dictionary(Dictionary::from_iter([("F1", Object::Reference(font_id))])),
        )]);
        let page_id = doc.add_object(Dictionary::from_iter([
            ("Type", Object::Name(b"Page".to_vec())),
            ("Parent", Object::Reference(pages_id)),
            (
                "MediaBox",
                Object::Array(vec![0.into(), 0.into(), 300.into(), 200.into()]),
            ),
            ("Resources", Object::Dictionary(resources)),
            ("Contents", Object::Reference(content_id)),
        ]));
        kids.push(Object::Reference(page_id));
    }
    doc.objects.insert(
        pages_id,
        Object::Dictionary(Dictionary::from_iter([
            ("Type", Object::Name(b"Pages".to_vec())),
            ("Kids", Object::Array(kids)),
            ("Count", Object::Integer(20)),
        ])),
    );
    let catalog_id = doc.add_object(Dictionary::from_iter([
        ("Type", Object::Name(b"Catalog".to_vec())),
        ("Pages", Object::Reference(pages_id)),
    ]));
    doc.trailer.set("Root", Object::Reference(catalog_id));
    doc.save(&source).expect("save 20p pdf");
    let full_len = std::fs::metadata(&source).expect("meta").len() as usize;

    let mut cache = PreviewDocCache::new();
    let preview_bytes = cache
        .render_page_to_bytes(
            &source,
            15,
            &[EditOperation::AddText {
                page: 15,
                x: 40.0,
                y: 80.0,
                text: "Vista previa".to_owned(),
                font_size: 12.0,
                color: PdfColor::black(),
                family: woffices_core::PdfFontFamily::Helvetica,
                bold: false,
                italic: false,
                rotation_deg: 0.0,
            }],
        )
        .expect("render single page preview");

    assert!(
        preview_bytes.len() < full_len / 2,
        "el mini-PDF ({}) debe ser mucho menor que el original ({full_len})",
        preview_bytes.len()
    );
    let reloaded = Document::load_mem(&preview_bytes).expect("reload mini-pdf");
    assert_eq!(reloaded.get_pages().len(), 1);
    let text = String::from_utf8_lossy(&preview_bytes);
    assert!(text.contains("(Vista previa) Tj"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn textbox_falls_back_to_base14_when_original_font_lacks_glyph_width() {
    let dir = std::env::temp_dir().join(format!("woffices-tb-fallback-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let source = dir.join("subset.pdf");
    let out = dir.join("subset_out.pdf");

    let mut doc = Document::with_version("1.4");
    let pages_id = doc.new_object_id();
    // Fuente con FirstChar=65 ('A') y ancho 0 para el código 80 ('P' = index 15).
    let mut widths = vec![Object::Integer(600); 26];
    widths[15] = Object::Integer(0);
    let font_id = doc.add_object(Dictionary::from_iter([
        ("Type", Object::Name(b"Font".to_vec())),
        ("Subtype", Object::Name(b"TrueType".to_vec())),
        ("BaseFont", Object::Name(b"ABCDEF+Subset".to_vec())),
        ("Encoding", Object::Name(b"WinAnsiEncoding".to_vec())),
        ("FirstChar", Object::Integer(65)),
        ("LastChar", Object::Integer(90)),
        ("Widths", Object::Array(widths)),
    ]));
    let stream = b"BT /F1 12 Tf 40 150 Td (HOLA) Tj ET".to_vec();
    let content_id = doc.add_object(Stream::new(Dictionary::new(), stream));
    let resources = Dictionary::from_iter([(
        "Font",
        Object::Dictionary(Dictionary::from_iter([("F1", Object::Reference(font_id))])),
    )]);
    let page_id = doc.add_object(Dictionary::from_iter([
        ("Type", Object::Name(b"Page".to_vec())),
        ("Parent", Object::Reference(pages_id)),
        (
            "MediaBox",
            Object::Array(vec![0.into(), 0.into(), 300.into(), 200.into()]),
        ),
        ("Resources", Object::Dictionary(resources)),
        ("Contents", Object::Reference(content_id)),
    ]));
    doc.objects.insert(
        pages_id,
        Object::Dictionary(Dictionary::from_iter([
            ("Type", Object::Name(b"Pages".to_vec())),
            ("Kids", Object::Array(vec![Object::Reference(page_id)])),
            ("Count", Object::Integer(1)),
        ])),
    );
    let catalog_id = doc.add_object(Dictionary::from_iter([
        ("Type", Object::Name(b"Catalog".to_vec())),
        ("Pages", Object::Reference(pages_id)),
    ]));
    doc.trailer.set("Root", Object::Reference(catalog_id));
    doc.save(&source).expect("save source");

    apply_edits(
        &source,
        &out,
        &[EditOperation::TextBox(woffices_core::TextBoxEdit {
            page: 0,
            original_rect: Some(PdfRect::new(35.0, 35.0, 80.0, 22.0)),
            bg_color: PdfColor::white(),
            rect: PdfRect::new(35.0, 35.0, 120.0, 22.0),
            text: "PRUEBA".to_owned(),
            spans: Vec::new(),
            font_size: 12.0,
            line_height: 1.25,
            first_line_indent: 0.0,
            align: woffices_core::PdfTextAlign::Left,
            color: PdfColor::black(),
            family: woffices_core::PdfFontFamily::Helvetica,
            bold: true,
            italic: false,
            underline: false,
            strikethrough: false,
            script: woffices_core::PdfTextScript::Normal,
            letter_spacing: 0.0,
            font_hint: None,
            preserve_original_font: true,
            source_font_name: None,
            rotation_deg: 0.0,
        })],
    )
    .expect("apply textbox with fallback");

    let raw = std::fs::read(&out).expect("read out");
    let text = String::from_utf8_lossy(&raw);
    assert!(
        text.contains("/WoffF"),
        "debe usar fuente Base-14 WoffF* cuando la original tiene ancho 0: {text}"
    );
    assert!(text.contains("(PRUEBA) Tj"), "falta PRUEBA: {text}");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn textbox_falls_back_to_base14_when_truetype_subset_lacks_new_glyph() {
    let dir = std::env::temp_dir().join(format!("woffices-tt-subset-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let source = dir.join("infolibros.pdf");
    let out = dir.join("infolibros_out.pdf");

    let mut doc = Document::with_version("1.4");
    let pages_id = doc.new_object_id();
    // TrueType subset con /Widths positivos en todo WinAnsi, pero prefijo ABCDEF+.
    let widths = vec![Object::Integer(550); 256];
    let font_id = doc.add_object(Dictionary::from_iter([
        ("Type", Object::Name(b"Font".to_vec())),
        ("Subtype", Object::Name(b"TrueType".to_vec())),
        ("BaseFont", Object::Name(b"ABCDEF+CanvaSans-Bold".to_vec())),
        ("Encoding", Object::Name(b"WinAnsiEncoding".to_vec())),
        ("FirstChar", Object::Integer(0)),
        ("LastChar", Object::Integer(255)),
        ("Widths", Object::Array(widths)),
    ]));
    let stream = b"BT /F1 18 Tf 40 150 Td (InfoLibros.org) Tj ET".to_vec();
    let content_id = doc.add_object(Stream::new(Dictionary::new(), stream));
    let resources = Dictionary::from_iter([(
        "Font",
        Object::Dictionary(Dictionary::from_iter([("F1", Object::Reference(font_id))])),
    )]);
    let page_id = doc.add_object(Dictionary::from_iter([
        ("Type", Object::Name(b"Page".to_vec())),
        ("Parent", Object::Reference(pages_id)),
        (
            "MediaBox",
            Object::Array(vec![0.into(), 0.into(), 300.into(), 200.into()]),
        ),
        ("Resources", Object::Dictionary(resources)),
        ("Contents", Object::Reference(content_id)),
    ]));
    doc.objects.insert(
        pages_id,
        Object::Dictionary(Dictionary::from_iter([
            ("Type", Object::Name(b"Pages".to_vec())),
            ("Kids", Object::Array(vec![Object::Reference(page_id)])),
            ("Count", Object::Integer(1)),
        ])),
    );
    let catalog_id = doc.add_object(Dictionary::from_iter([
        ("Type", Object::Name(b"Catalog".to_vec())),
        ("Pages", Object::Reference(pages_id)),
    ]));
    doc.trailer.set("Root", Object::Reference(catalog_id));
    doc.save(&source).expect("save source");

    apply_edits(
        &source,
        &out,
        &[EditOperation::TextBox(woffices_core::TextBoxEdit {
            page: 0,
            original_rect: Some(PdfRect::new(35.0, 30.0, 160.0, 28.0)),
            bg_color: PdfColor::white(),
            rect: PdfRect::new(35.0, 30.0, 160.0, 28.0),
            text: "InfoLibros.xd".to_owned(),
            spans: Vec::new(),
            font_size: 18.0,
            line_height: 1.25,
            first_line_indent: 0.0,
            align: woffices_core::PdfTextAlign::Left,
            color: PdfColor::black(),
            family: woffices_core::PdfFontFamily::Helvetica,
            bold: true,
            italic: false,
            underline: false,
            strikethrough: false,
            script: woffices_core::PdfTextScript::Normal,
            letter_spacing: 0.0,
            font_hint: None,
            preserve_original_font: true,
            source_font_name: None,
            rotation_deg: 0.0,
        })],
    )
    .expect("apply textbox with subset fallback");

    let raw = std::fs::read(&out).expect("read out");
    let text = String::from_utf8_lossy(&raw);
    assert!(
        text.contains("/WoffF"),
        "debe usar fuente Base-14 WoffF* cuando un TrueType subset no tenía 'x'/'d': {text}"
    );
    assert!(
        text.contains("(InfoLibros.xd) Tj"),
        "falta InfoLibros.xd: {text}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn extract_single_page_doc_ignores_cross_page_annot_links() {
    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let page1_id = doc.new_object_id();
    let page2_id = doc.new_object_id();
    let page3_id = doc.new_object_id();
    let page3_heavy_stream = doc.add_object(lopdf::Stream::new(
        Dictionary::new(),
        b"PESADO-PAGINA-3".to_vec(),
    ));
    let link_annot = doc.add_object(Dictionary::from_iter([
        ("Type", Object::Name(b"Annot".to_vec())),
        ("Subtype", Object::Name(b"Link".to_vec())),
        ("P", Object::Reference(page1_id)),
        (
            "Dest",
            Object::Array(vec![
                Object::Reference(page2_id),
                Object::Name(b"Fit".to_vec()),
            ]),
        ),
    ]));
    let c1 = doc.add_object(lopdf::Stream::new(
        Dictionary::new(),
        b"BT (Uno) Tj ET".to_vec(),
    ));
    doc.objects.insert(
        page1_id,
        Object::Dictionary(Dictionary::from_iter([
            ("Type", Object::Name(b"Page".to_vec())),
            ("Parent", Object::Reference(pages_id)),
            (
                "MediaBox",
                Object::Array(vec![0.into(), 0.into(), 300.into(), 200.into()]),
            ),
            ("Contents", Object::Reference(c1)),
            ("Annots", Object::Array(vec![Object::Reference(link_annot)])),
        ])),
    );
    doc.objects.insert(
        page2_id,
        Object::Dictionary(Dictionary::from_iter([
            ("Type", Object::Name(b"Page".to_vec())),
            ("Parent", Object::Reference(pages_id)),
            (
                "MediaBox",
                Object::Array(vec![0.into(), 0.into(), 300.into(), 200.into()]),
            ),
        ])),
    );
    doc.objects.insert(
        page3_id,
        Object::Dictionary(Dictionary::from_iter([
            ("Type", Object::Name(b"Page".to_vec())),
            ("Parent", Object::Reference(pages_id)),
            (
                "MediaBox",
                Object::Array(vec![0.into(), 0.into(), 300.into(), 200.into()]),
            ),
            ("Contents", Object::Reference(page3_heavy_stream)),
        ])),
    );
    doc.objects.insert(
        pages_id,
        Object::Dictionary(Dictionary::from_iter([
            ("Type", Object::Name(b"Pages".to_vec())),
            (
                "Kids",
                Object::Array(vec![
                    Object::Reference(page1_id),
                    Object::Reference(page2_id),
                    Object::Reference(page3_id),
                ]),
            ),
            ("Count", Object::Integer(3)),
        ])),
    );
    let catalog_id = doc.add_object(Dictionary::from_iter([
        ("Type", Object::Name(b"Catalog".to_vec())),
        ("Pages", Object::Reference(pages_id)),
    ]));
    doc.trailer.set("Root", Object::Reference(catalog_id));

    let mini = extract_single_page_doc(&doc, 0).expect("extract page 0");
    assert_eq!(mini.get_pages().len(), 1);
    assert!(
        !mini.objects.contains_key(&page2_id),
        "no debe arrastrar page2"
    );
    assert!(
        !mini.objects.contains_key(&page3_id),
        "no debe arrastrar page3"
    );
    assert!(
        !mini.objects.contains_key(&page3_heavy_stream),
        "no debe arrastrar streams de page3"
    );
    assert!(
        !mini.objects.contains_key(&link_annot),
        "debe omitir /Annots en vista previa"
    );
}

#[test]
fn mixed_spans_emit_distinct_base_fonts_in_pdf() {
    let dir = std::env::temp_dir().join(format!("woffices_mixed_spans_{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let source = dir.join("source.pdf");
    let out = dir.join("out.pdf");
    make_test_pdf(&source);

    let regular = woffices_core::TextSpanStyle::new(
        woffices_core::PdfFontFamily::Helvetica,
        false,
        false,
        PdfColor::black(),
    );
    let bold = woffices_core::TextSpanStyle::new(
        woffices_core::PdfFontFamily::Helvetica,
        true,
        false,
        PdfColor::black(),
    );
    let bold_italic = woffices_core::TextSpanStyle::new(
        woffices_core::PdfFontFamily::Helvetica,
        true,
        true,
        PdfColor::black(),
    );
    let spans = vec![
        woffices_core::TextSpan {
            text: "La ".to_owned(),
            style: regular,
        },
        woffices_core::TextSpan {
            text: "Carta ".to_owned(),
            style: bold,
        },
        woffices_core::TextSpan {
            text: "(Letter)".to_owned(),
            style: bold_italic,
        },
        woffices_core::TextSpan {
            text: " texto de edicion".to_owned(),
            style: regular,
        },
    ];

    apply_edits(
        &source,
        &out,
        &[EditOperation::TextBox(woffices_core::TextBoxEdit {
            page: 0,
            original_rect: None,
            bg_color: PdfColor::white(),
            rect: PdfRect::new(40.0, 40.0, 420.0, 30.0),
            text: "La Carta (Letter) texto de edicion".to_owned(),
            spans,
            font_size: 11.0,
            line_height: 1.25,
            first_line_indent: 0.0,
            align: woffices_core::PdfTextAlign::Left,
            color: PdfColor::black(),
            family: woffices_core::PdfFontFamily::Helvetica,
            bold: false,
            italic: false,
            underline: false,
            strikethrough: false,
            script: woffices_core::PdfTextScript::Normal,
            letter_spacing: 0.0,
            font_hint: None,
            preserve_original_font: false,
            source_font_name: None,
            rotation_deg: 0.0,
        })],
    )
    .expect("apply mixed spans textbox");

    let saved = Document::load(&out).expect("load out");
    let page_id = *saved.get_pages().get(&1).expect("page 1");
    let res_obj = saved
        .get_dictionary(page_id)
        .expect("page dict")
        .get(b"Resources")
        .expect("Resources");
    let res = saved
        .dereference(res_obj)
        .expect("deref Resources")
        .1
        .as_dict()
        .expect("Resources dict");
    let font_obj = res.get(b"Font").expect("Font");
    let fonts = saved
        .dereference(font_obj)
        .expect("deref Font")
        .1
        .as_dict()
        .expect("Font dict");
    let base_fonts: Vec<String> = fonts
        .iter()
        .filter_map(|(_, obj)| saved.dereference(obj).ok())
        .filter_map(|(_, obj)| obj.as_dict().ok())
        .filter_map(|d| d.get(b"BaseFont").ok())
        .filter_map(|bf| bf.as_name().ok())
        .map(|n| String::from_utf8_lossy(n).into_owned())
        .collect();
    assert!(
        base_fonts.iter().any(|f| f == "Helvetica"),
        "falta Helvetica: {base_fonts:?}"
    );
    assert!(
        base_fonts.iter().any(|f| f == "Helvetica-Bold"),
        "falta Helvetica-Bold: {base_fonts:?}"
    );
    assert!(
        base_fonts.iter().any(|f| f == "Helvetica-BoldOblique"),
        "falta Helvetica-BoldOblique: {base_fonts:?}"
    );
    let decoded = saved.get_page_content(page_id).expect("page content");
    let content = Content::decode(&decoded).expect("decode content");
    let tj_runs: Vec<String> = content
        .operations
        .iter()
        .filter(|op| op.operator == "Tj")
        .filter_map(|op| op.operands.first()?.as_str().ok())
        .map(|bytes| String::from_utf8_lossy(bytes).into_owned())
        .collect();
    assert!(
        tj_runs.iter().any(|t| t.contains("Carta")),
        "falta Carta en Tj: {tj_runs:?}"
    );
    assert!(
        tj_runs.iter().any(|t| t.trim() == "(Letter)"),
        "falta (Letter) en Tj: {tj_runs:?}"
    );
    assert!(
        tj_runs.iter().any(|t| t.contains("texto de edicion")),
        "falta texto de edicion en Tj: {tj_runs:?}"
    );

    let _ = std::fs::remove_file(&out);
    let _ = std::fs::remove_file(&source);
    let _ = std::fs::remove_dir(&dir);
}

#[test]
fn embedded_ofl_fonts_write_truetype_fontfile2_and_deduplicate() {
    let dir = std::env::temp_dir().join(format!("woffices_ofl_embed_{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let source = dir.join("source.pdf");
    let out = dir.join("out.pdf");
    make_test_pdf(&source);

    let ops = vec![
        EditOperation::AddText {
            page: 0,
            x: 30.0,
            y: 40.0,
            text: "Open Sans Español €".to_owned(),
            font_size: 12.0,
            color: PdfColor::black(),
            family: woffices_core::PdfFontFamily::OpenSans,
            bold: false,
            italic: false,
            rotation_deg: 0.0,
        },
        EditOperation::AddText {
            page: 0,
            x: 30.0,
            y: 60.0,
            text: "Segunda línea Open Sans".to_owned(),
            font_size: 12.0,
            color: PdfColor::black(),
            family: woffices_core::PdfFontFamily::OpenSans,
            bold: false,
            italic: false,
            rotation_deg: 0.0,
        },
        EditOperation::AddText {
            page: 0,
            x: 30.0,
            y: 80.0,
            text: "TÍTULO MONTSERRAT".to_owned(),
            font_size: 14.0,
            color: PdfColor::black(),
            family: woffices_core::PdfFontFamily::Montserrat,
            bold: true,
            italic: true,
            rotation_deg: 0.0,
        },
        EditOperation::AddText {
            page: 0,
            x: 30.0,
            y: 100.0,
            text: "Cuerpo editorial Lora — prueba".to_owned(),
            font_size: 12.0,
            color: PdfColor::black(),
            family: woffices_core::PdfFontFamily::Lora,
            bold: false,
            italic: false,
            rotation_deg: 0.0,
        },
        EditOperation::AddText {
            page: 0,
            x: 30.0,
            y: 120.0,
            text: "Roboto Español €".to_owned(),
            font_size: 12.0,
            color: PdfColor::black(),
            family: woffices_core::PdfFontFamily::Roboto,
            bold: false,
            italic: false,
            rotation_deg: 0.0,
        },
        EditOperation::AddText {
            page: 0,
            x: 30.0,
            y: 140.0,
            text: "Poppins Título".to_owned(),
            font_size: 12.0,
            color: PdfColor::black(),
            family: woffices_core::PdfFontFamily::Poppins,
            bold: true,
            italic: false,
            rotation_deg: 0.0,
        },
        EditOperation::AddText {
            page: 0,
            x: 30.0,
            y: 160.0,
            text: "Merriweather libro".to_owned(),
            font_size: 12.0,
            color: PdfColor::black(),
            family: woffices_core::PdfFontFamily::Merriweather,
            bold: false,
            italic: true,
            rotation_deg: 0.0,
        },
        EditOperation::AddText {
            page: 0,
            x: 30.0,
            y: 180.0,
            text: "let x = 42; // JetBrains".to_owned(),
            font_size: 10.0,
            color: PdfColor::black(),
            family: woffices_core::PdfFontFamily::JetBrainsMono,
            bold: false,
            italic: false,
            rotation_deg: 0.0,
        },
    ];

    apply_edits(&source, &out, &ops).expect("apply embedded OFL edits");
    let saved = Document::load(&out).expect("load saved");

    let mut found_fonts: Vec<String> = Vec::new();
    for obj in saved.objects.values() {
        let Ok(dict) = obj.as_dict() else { continue };
        if dict.get(b"Subtype").and_then(Object::as_name).ok() != Some(b"TrueType") {
            continue;
        }
        let base = dict
            .get(b"BaseFont")
            .and_then(Object::as_name)
            .map(|n| String::from_utf8_lossy(n).into_owned())
            .unwrap_or_default();
        let widths = dict
            .get(b"Widths")
            .and_then(Object::as_array)
            .expect("Widths array");
        assert_eq!(widths.len(), 256, "Widths de {base}");
        let desc_id = dict
            .get(b"FontDescriptor")
            .and_then(Object::as_reference)
            .expect("FontDescriptor ref");
        let desc = saved.get_dictionary(desc_id).expect("FontDescriptor dict");
        let ff2_id = desc
            .get(b"FontFile2")
            .and_then(Object::as_reference)
            .expect("FontFile2 ref");
        let ff2 = saved
            .get_object(ff2_id)
            .and_then(Object::as_stream)
            .expect("FontFile2 stream");
        assert!(!ff2.content.is_empty(), "FontFile2 vacío para {base}");
        found_fonts.push(base);
    }

    // OpenSans-Regular debe aparecer una sola vez (deduplicada).
    assert_eq!(
        found_fonts
            .iter()
            .filter(|n| n.as_str() == "OpenSans-Regular")
            .count(),
        1,
        "deduplicación falló: {found_fonts:?}"
    );
    assert!(
        found_fonts.iter().any(|n| n == "Montserrat-BoldItalic"),
        "falta Montserrat-BoldItalic: {found_fonts:?}"
    );
    assert!(
        found_fonts.iter().any(|n| n == "Lora-Regular"),
        "falta Lora-Regular: {found_fonts:?}"
    );
    assert!(
        found_fonts.iter().any(|n| n == "Roboto-Regular"),
        "falta Roboto-Regular: {found_fonts:?}"
    );
    assert!(
        found_fonts.iter().any(|n| n == "Poppins-Bold"),
        "falta Poppins-Bold: {found_fonts:?}"
    );
    assert!(
        found_fonts.iter().any(|n| n == "Merriweather-Italic"),
        "falta Merriweather-Italic: {found_fonts:?}"
    );
    assert!(
        found_fonts.iter().any(|n| n == "JetBrainsMono-Regular"),
        "falta JetBrainsMono-Regular: {found_fonts:?}"
    );

    let _ = std::fs::remove_file(&out);
    let _ = std::fs::remove_file(&source);
    let _ = std::fs::remove_dir(&dir);
}

#[test]
fn underline_strikethrough_and_justify_emit_vector_and_tw_ops() {
    let dir = std::env::temp_dir().join(format!("woffices-deco-justify-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let source = dir.join("base.pdf");
    let out = dir.join("out.pdf");
    make_test_pdf(&source);

    let ops = [EditOperation::TextBox(woffices_core::TextBoxEdit {
        page: 0,
        original_rect: None,
        bg_color: PdfColor::white(),
        rect: PdfRect::new(40.0, 60.0, 140.0, 80.0),
        text: "Esta frase larga debe justificarse en varias lineas limpiamente.".to_owned(),
        spans: Vec::new(),
        font_size: 11.0,
        line_height: 1.25,
        first_line_indent: 0.0,
        align: woffices_core::PdfTextAlign::Justify,
        color: PdfColor::black(),
        family: woffices_core::PdfFontFamily::Helvetica,
        bold: false,
        italic: false,
        underline: true,
        strikethrough: true,
        script: woffices_core::PdfTextScript::Normal,
        letter_spacing: 0.0,
        font_hint: None,
        preserve_original_font: false,
        source_font_name: None,
        rotation_deg: 0.0,
    })];
    apply_edits(&source, &out, &ops).expect("apply edits");
    let saved = Document::load(&out).expect("load saved");
    let page_id = *saved.get_pages().get(&1).expect("page 1");
    let content_bytes = saved.get_page_content(page_id).expect("page content");
    let content = Content::decode(&content_bytes).expect("decode content");
    let has_tw = content.operations.iter().any(|op| op.operator == "Tw");
    let stroke_count = content
        .operations
        .iter()
        .filter(|op| op.operator == "S")
        .count();
    assert!(has_tw, "falta operador Tw para texto justificado");
    assert!(
        stroke_count >= 2,
        "esperaba trazos vectoriales de subrayado y tachado, obtuve {stroke_count}"
    );

    let _ = std::fs::remove_file(&out);
    let _ = std::fs::remove_file(&source);
    let _ = std::fs::remove_dir(&dir);
}

#[test]
fn script_and_letter_spacing_emit_tc_and_scaled_font_size() {
    let dir = std::env::temp_dir().join(format!("woffices-script-tc-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let source = dir.join("base.pdf");
    let out = dir.join("out.pdf");
    make_test_pdf(&source);

    let base = woffices_core::TextSpanStyle::new(
        woffices_core::PdfFontFamily::Helvetica,
        false,
        false,
        PdfColor::black(),
    );
    let sup = base.with_script(woffices_core::PdfTextScript::Superscript);
    let ops = [EditOperation::TextBox(woffices_core::TextBoxEdit {
        page: 0,
        original_rect: None,
        bg_color: PdfColor::white(),
        rect: PdfRect::new(40.0, 60.0, 180.0, 40.0),
        text: "m2".to_owned(),
        spans: vec![
            woffices_core::TextSpan {
                text: "m".to_owned(),
                style: base,
            },
            woffices_core::TextSpan {
                text: "2".to_owned(),
                style: sup,
            },
        ],
        font_size: 20.0,
        line_height: 1.25,
        first_line_indent: 0.0,
        align: woffices_core::PdfTextAlign::Left,
        color: PdfColor::black(),
        family: woffices_core::PdfFontFamily::Helvetica,
        bold: false,
        italic: false,
        underline: false,
        strikethrough: false,
        script: woffices_core::PdfTextScript::Normal,
        letter_spacing: 1.5,
        font_hint: None,
        preserve_original_font: false,
        source_font_name: None,
        rotation_deg: 0.0,
    })];
    apply_edits(&source, &out, &ops).expect("apply edits");
    let saved = Document::load(&out).expect("load saved");
    let page_id = *saved.get_pages().get(&1).expect("page 1");
    let content_bytes = saved.get_page_content(page_id).expect("page content");
    let content = Content::decode(&content_bytes).expect("decode content");
    assert!(
        content.operations.iter().any(|op| op.operator == "Tc"),
        "falta operador Tc para tracking"
    );
    let has_scaled_tf = content.operations.iter().any(|op| {
        op.operator == "Tf"
            && op.operands.get(1).is_some_and(|o| match o {
                Object::Real(v) => (*v - 12.4).abs() < 0.2,
                _ => false,
            })
    });
    assert!(has_scaled_tf, "falta Tf escalado para superíndice");

    let _ = std::fs::remove_file(&out);
    let _ = std::fs::remove_file(&source);
    let _ = std::fs::remove_dir(&dir);
}
