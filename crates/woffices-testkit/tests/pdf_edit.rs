//! Pruebas de integración Fase 2 para el motor nativo `woffices-pdf-edit`.

#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

use woffices_core::{EditOperation, PdfRect};
use woffices_pdf_edit::apply_edits;
use woffices_testkit::{
    TempDir, differences_encoding_pdf, multi_operator_pdf, shared_form_xobject_pdf, tj_kerning_pdf,
    tounicode_subset_pdf,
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
