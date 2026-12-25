//! Pruebas de integración Fase 2 para el motor nativo `woffices-pdf-edit`.

#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

use woffices_core::{EditOperation, PdfColor, PdfRect};
use woffices_pdf_edit::{
    PageOperation, apply_edits, apply_edits_overwrite_with_backup, apply_page_operations,
    apply_page_operations_overwrite,
};
use woffices_testkit::{
    TempDir, differences_encoding_pdf, multi_operator_pdf, nested_pages_tree_pdf, rotated_page_pdf,
    shared_form_xobject_pdf, tj_kerning_pdf, tounicode_subset_pdf,
};

#[test]
fn replace_text_preserves_tj_array_and_kerning_and_supports_multiple_edits() {
    let tmp = TempDir::new("woffices-pdf-edit-tj").expect("temp dir");
    let source = tmp.path().join("tj.pdf");
    let out = tmp.path().join("tj_out.pdf");
    std::fs::write(&source, tj_kerning_pdf()).expect("write source");

    let report = apply_edits(
        &source,
        &out,
        &[
            EditOperation::ReplaceText {
                page: 0,
                rect: PdfRect::new(45.0, 35.0, 140.0, 22.0),
                original: "Hola".to_owned(),
                replacement: "Chao".to_owned(),
            },
            EditOperation::ReplaceText {
                page: 0,
                rect: PdfRect::new(45.0, 35.0, 140.0, 22.0),
                original: "mundo".to_owned(),
                replacement: "Woffices".to_owned(),
            },
        ],
    )
    .expect("replace TJ");

    assert_eq!(report.operations_applied, 2);
    let raw = std::fs::read(&out).expect("read out");
    let text = String::from_utf8_lossy(&raw);
    assert!(text.contains("TJ"), "debe preservar operador TJ: {text}");
    assert!(text.contains("-25"), "debe preservar kerning -25: {text}");
    assert!(text.contains("(Chao)"), "falta Chao: {text}");
    assert!(text.contains("( Woffices!)"), "falta Woffices!: {text}");
}

#[test]
fn replace_text_matches_across_consecutive_operators() {
    let tmp = TempDir::new("woffices-pdf-edit-multiop").expect("temp dir");
    let source = tmp.path().join("multi.pdf");
    let out = tmp.path().join("multi_out.pdf");
    std::fs::write(&source, multi_operator_pdf()).expect("write source");

    let report = apply_edits(
        &source,
        &out,
        &[EditOperation::ReplaceText {
            page: 0,
            rect: PdfRect::new(45.0, 35.0, 160.0, 22.0),
            original: "Hola mundo".to_owned(),
            replacement: "Editado".to_owned(),
        }],
    )
    .expect("replace multi-op");

    assert_eq!(report.operations_applied, 1);
    let raw = std::fs::read(&out).expect("read out");
    let text = String::from_utf8_lossy(&raw);
    assert!(text.contains("(Editado) Tj"), "falta Editado: {text}");
    assert!(!text.contains("(mundo)"), "mundo debía limpiarse: {text}");
}

#[test]
fn replace_text_respects_differences_encoding() {
    let tmp = TempDir::new("woffices-pdf-edit-diff").expect("temp dir");
    let source = tmp.path().join("diff.pdf");
    let out = tmp.path().join("diff_out.pdf");
    std::fs::write(&source, differences_encoding_pdf()).expect("write source");

    let report = apply_edits(
        &source,
        &out,
        &[EditOperation::ReplaceText {
            page: 0,
            rect: PdfRect::new(45.0, 35.0, 100.0, 22.0),
            original: "año €".to_owned(),
            replacement: "niño €".to_owned(),
        }],
    )
    .expect("replace differences");

    assert_eq!(report.operations_applied, 1);
    let raw = std::fs::read(&out).expect("read out");
    // En /Differences, 130 (0x82) es ñ y 131 (0x83) es € (no los bytes WinAnsi).
    let expected = [b'n', b'i', 130, b'o', b' ', 131];
    assert!(
        raw.windows(expected.len()).any(|w| w == expected),
        "debe emitir los códigos /Differences exactos"
    );
}

#[test]
fn replace_text_supports_tounicode_type0_and_rejects_missing_glyph() {
    let tmp = TempDir::new("woffices-pdf-edit-tounicode").expect("temp dir");
    let source = tmp.path().join("cid.pdf");
    let out = tmp.path().join("cid_out.pdf");
    std::fs::write(&source, tounicode_subset_pdf()).expect("write source");

    let report = apply_edits(
        &source,
        &out,
        &[EditOperation::ReplaceText {
            page: 0,
            rect: PdfRect::new(45.0, 35.0, 140.0, 22.0),
            original: "mundo".to_owned(),
            replacement: "Woffices".to_owned(),
        }],
    )
    .expect("replace Type0 with ToUnicode");
    assert_eq!(report.operations_applied, 1);

    let raw = std::fs::read(&out).expect("read out");
    let text = String::from_utf8_lossy(&raw).to_ascii_uppercase();
    assert!(
        text.contains("000A0002000B000B000C000D000E000F"),
        "debe escribir los CIDs de 'Woffices' en hexadecimal: {text}"
    );

    let fail_out = tmp.path().join("cid_fail.pdf");
    let err = apply_edits(
        &source,
        &fail_out,
        &[EditOperation::ReplaceText {
            page: 0,
            rect: PdfRect::new(45.0, 35.0, 140.0, 22.0),
            original: "mundo".to_owned(),
            replacement: "Zebra".to_owned(),
        }],
    )
    .expect_err("debe rechazar glifos fuera del subconjunto /ToUnicode");
    assert!(err.to_string().contains("/ToUnicode"), "error: {err}");
    assert!(!fail_out.exists());
}

#[test]
fn replace_text_in_shared_form_xobject_clones_for_target_page_only() {
    let tmp = TempDir::new("woffices-pdf-edit-form").expect("temp dir");
    let source = tmp.path().join("form.pdf");
    let out = tmp.path().join("form_out.pdf");
    std::fs::write(&source, shared_form_xobject_pdf()).expect("write source");

    let report = apply_edits(
        &source,
        &out,
        &[EditOperation::ReplaceText {
            page: 0,
            rect: PdfRect::new(45.0, 25.0, 120.0, 35.0),
            original: "Cabecera".to_owned(),
            replacement: "Portada".to_owned(),
        }],
    )
    .expect("replace inside shared Form XObject");

    assert_eq!(report.operations_applied, 1);
    let raw = std::fs::read(&out).expect("read out");
    let text = String::from_utf8_lossy(&raw);
    assert!(text.contains("(Portada) Tj"), "página 0 debe decir Portada");
    assert!(
        text.contains("(Cabecera) Tj"),
        "página 1 debe conservar Cabecera intacta"
    );
}

#[test]
fn highlight_and_sticky_note_write_valid_pdf_annots_with_utf16() {
    let tmp = TempDir::new("woffices-pdf-edit-annot").expect("temp dir");
    let source = tmp.path().join("src.pdf");
    let out = tmp.path().join("annot_out.pdf");
    std::fs::write(&source, tj_kerning_pdf()).expect("write source");

    let report = apply_edits(
        &source,
        &out,
        &[
            EditOperation::Highlight {
                page: 0,
                rects: vec![PdfRect::new(40.0, 30.0, 120.0, 16.0)],
                color: PdfColor::rgba(1.0, 0.88, 0.28, 1.0),
            },
            EditOperation::StickyNote {
                page: 0,
                rect: PdfRect::new(180.0, 30.0, 22.0, 22.0),
                contents: "Revisión español: ñ á é".to_owned(),
                color: PdfColor::rgba(0.45, 0.78, 1.0, 1.0),
            },
        ],
    )
    .expect("apply annotations");

    assert_eq!(report.operations_applied, 2);
    let raw = std::fs::read(&out).expect("read out");
    let text = String::from_utf8_lossy(&raw);
    assert!(
        text.contains("/Subtype/Highlight"),
        "falta Highlight: {text}"
    );
    assert!(text.contains("/QuadPoints"), "falta QuadPoints: {text}");
    assert!(text.contains("/Subtype/Text"), "falta StickyNote: {text}");
    assert!(text.contains("/Annots"), "falta /Annots en página: {text}");
    assert!(
        text.to_ascii_uppercase().contains("FEFF"),
        "la nota debe codificarse en UTF-16BE con BOM: {text}"
    );
}

#[test]
fn rotate_delete_reorder_and_insert_blank_pages_flatten_nested_tree() {
    let tmp = TempDir::new("woffices-pdf-edit-pages").expect("temp dir");
    let source = tmp.path().join("nested.pdf");
    let out = tmp.path().join("pages_out.pdf");
    std::fs::write(&source, nested_pages_tree_pdf()).expect("write source");

    let report = apply_page_operations(
        &source,
        &out,
        &[
            PageOperation::Rotate {
                page: 0,
                delta_degrees: 90,
            },
            PageOperation::Reorder {
                order: vec![2, 0, 1],
            },
            PageOperation::InsertBlank {
                after_page: Some(1),
                width: 300.0,
                height: 200.0,
            },
            PageOperation::Delete { page: 3 },
        ],
    )
    .expect("apply page operations");

    assert_eq!(report.operations_applied, 4);
    let raw = std::fs::read(&out).expect("read out");
    let text = String::from_utf8_lossy(&raw);
    assert!(
        text.contains("/Count 3"),
        "debe resultar en 3 páginas: {text}"
    );
    assert!(
        text.contains("/Rotate 90"),
        "debe conservar /Rotate 90: {text}"
    );
    assert!(
        text.matches("/MediaBox[0 0 300 200]").count() >= 3,
        "debe propagar /MediaBox a cada página hoja tras aplanar el árbol: {text}"
    );
}

#[test]
fn overwrite_with_backup_creates_unique_bak_and_preserves_original_bytes() {
    let tmp = TempDir::new("woffices-pdf-edit-bak").expect("temp dir");
    let source = tmp.path().join("doc.pdf");
    let orig_bytes = tj_kerning_pdf();
    std::fs::write(&source, &orig_bytes).expect("write source");

    let (report, bak1) = apply_edits_overwrite_with_backup(
        &source,
        &[EditOperation::Highlight {
            page: 0,
            rects: vec![PdfRect::new(10.0, 10.0, 60.0, 14.0)],
            color: PdfColor::rgba(1.0, 0.9, 0.3, 1.0),
        }],
    )
    .expect("first overwrite");
    assert_eq!(report.output, source);
    assert!(bak1.ends_with("doc.pdf.bak"), "bak1: {}", bak1.display());
    assert_eq!(std::fs::read(&bak1).expect("read bak1"), orig_bytes);

    let (_, bak2) = apply_page_operations_overwrite(
        &source,
        &[PageOperation::Rotate {
            page: 0,
            delta_degrees: 90,
        }],
    )
    .expect("second overwrite");
    assert!(
        bak2.ends_with("doc.pdf.bak.1"),
        "no debe pisar respaldo previo: {}",
        bak2.display()
    );
    assert_ne!(std::fs::read(&source).expect("read updated"), orig_bytes);
}

#[test]
fn annotations_work_on_rotated_pages_90_180_270() {
    let tmp = TempDir::new("woffices-pdf-edit-rot").expect("temp dir");
    for rot in [90, 180, 270] {
        let source = tmp.path().join(format!("rot_{rot}.pdf"));
        let out = tmp.path().join(format!("rot_{rot}_out.pdf"));
        std::fs::write(&source, rotated_page_pdf(rot)).expect("write rotated source");

        let report = apply_edits(
            &source,
            &out,
            &[
                EditOperation::Highlight {
                    page: 0,
                    rects: vec![PdfRect::new(20.0, 20.0, 80.0, 14.0)],
                    color: PdfColor::rgba(1.0, 0.88, 0.28, 1.0),
                },
                EditOperation::StickyNote {
                    page: 0,
                    rect: PdfRect::new(110.0, 20.0, 22.0, 22.0),
                    contents: format!("Nota {rot}°"),
                    color: PdfColor::rgba(1.0, 0.88, 0.32, 1.0),
                },
            ],
        )
        .expect("annotate rotated page");
        assert_eq!(report.operations_applied, 2);

        let raw = std::fs::read(&out).expect("read out");
        let text = String::from_utf8_lossy(&raw);
        assert!(text.contains("/Subtype/Highlight"));
        assert!(text.contains("/Subtype/Text"));
        assert!(text.contains(&format!("/Rotate {rot}")));
    }
}
