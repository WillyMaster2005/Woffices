//! Pruebas de integración transversales usando el corpus determinista de `woffices-testkit`.

#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

use std::path::PathBuf;

use woffices_core::{
    DocumentFilter, DocumentId, SortKey, build_snippet, is_scanned_document, normalize_page_text,
};
use woffices_import::{ImportAction, ScanOptions, plan_import, scan_pdf_files};
use woffices_search::{SearchIndex, parse_query};
use woffices_store::{CatalogStore, DocumentRecord, decode_backup_json, encode_backup_json};
use woffices_testkit::{FixtureCorpus, TempDir, synthetic_extracted_document};

#[test]
fn fixture_corpus_scan_detects_duplicates_and_unicode_paths() {
    let tmp = TempDir::new("woffices-testkit-import").expect("temp dir");
    let manifest = FixtureCorpus::write_to(tmp.path()).expect("write fixtures");

    let scanned = scan_pdf_files(manifest.root.as_path(), &ScanOptions::default()).expect("scan");
    assert_eq!(
        scanned.len(),
        9,
        "esperaba 9 PDFs (excluyendo notes.txt): {scanned:?}"
    );
    assert!(
        scanned.iter().any(|c| c.path == manifest.weird_name),
        "faltó archivo con espacios, ñ y extensión .PDF"
    );
    assert!(
        scanned.iter().any(|c| c.path == manifest.nested),
        "faltó archivo anidado en nested/subdir"
    );

    let actions = plan_import(&scanned, &[]);
    let new_count = actions
        .iter()
        .filter(|action| matches!(action, ImportAction::New(_)))
        .count();
    let dup_count = actions
        .iter()
        .filter(|action| matches!(action, ImportAction::Duplicate { .. }))
        .count();
    assert_eq!(
        new_count, 8,
        "8 contenidos distintos (dup_a/dup_b colisionan)"
    );
    assert_eq!(dup_count, 1, "dup_b debe detectarse como duplicado");
}

#[test]
fn catalog_folder_filter_and_backup_round_trip() {
    let tmp = TempDir::new("woffices-testkit-store").expect("temp dir");
    let db_path = tmp.path().join("catalog.redb");
    let store = CatalogStore::open(&db_path).expect("open catalog");

    let mut redes = DocumentRecord::new_pending(
        DocumentId::new("doc-1"),
        PathBuf::from(r"C:\Biblioteca\Universidad\Redes\guia.pdf"),
        "a".repeat(64),
        10_240,
        0,
        "2026-12-25T10:00:00Z".to_owned(),
    );
    redes.title = "Guía de Redes".to_owned();
    redes.favorite = true;
    redes.read = true;
    redes.tags = vec!["Universidad".to_owned(), "Redes".to_owned()];
    store.upsert_document(&redes).expect("upsert redes");

    let mut novela = DocumentRecord::new_pending(
        DocumentId::new("doc-2"),
        PathBuf::from(r"C:\Biblioteca\Libros\novela.pdf"),
        "b".repeat(64),
        20_480,
        0,
        "2026-12-25T10:05:00Z".to_owned(),
    );
    novela.title = "Novela".to_owned();
    store.upsert_document(&novela).expect("upsert novela");

    let filtered = store
        .query(
            &DocumentFilter::new()
                .with_folder(Some(r"C:\Biblioteca\Universidad".to_owned()))
                .with_sort(SortKey::Title),
        )
        .expect("query folder");
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0].id, "doc-1");

    let backup = store
        .export_backup(
            vec!["is:favorite arquitectura".to_owned()],
            "2026-12-25T12:00:00Z".to_owned(),
        )
        .expect("export backup");
    let json = encode_backup_json(&backup).expect("encode");
    let decoded = decode_backup_json(&json).expect("decode");

    let restored_store = CatalogStore::open(tmp.path().join("restored.redb")).expect("open");
    let mut empty_redes = DocumentRecord::new_pending(
        DocumentId::new("doc-1b"),
        PathBuf::from(r"D:\OtroEquipo\guia.pdf"),
        "a".repeat(64),
        10_240,
        0,
        "2026-12-25T11:00:00Z".to_owned(),
    );
    empty_redes.title = "guia".to_owned();
    restored_store
        .upsert_document(&empty_redes)
        .expect("upsert target");

    let report = restored_store
        .import_backup(&decoded, "2026-12-25T12:05:00Z")
        .expect("import backup");
    assert_eq!(report.updated_documents, 1);

    let after = restored_store
        .get_document("doc-1b")
        .expect("get")
        .expect("exists");
    assert!(after.favorite);
    assert!(after.read);
    assert_eq!(after.tags, vec!["Universidad", "Redes"]);
}

#[test]
fn search_index_is_idempotent_and_matches_phrases_and_tags() {
    let tmp = TempDir::new("woffices-testkit-search").expect("temp dir");
    let index = SearchIndex::open(tmp.path().join("index")).expect("open index");

    let doc = synthetic_extracted_document(7, 3);
    let title = doc.metadata.title.as_deref().unwrap_or("Manual");
    let tags = vec!["rust".to_owned(), "auditoria".to_owned()];

    for _ in 0..2 {
        let pages = doc.pages.iter().map(|page| (page.page, page.text.as_str()));
        index
            .index_document("doc-7", title, &tags, pages, true)
            .expect("index doc");
    }

    let query = parse_query("manual tag:auditoria").expect("parse");
    let hits = index.search(&query, 10).expect("search");
    assert_eq!(hits.len(), 1, "re-indexar no debe duplicar documentos");
    assert_eq!(hits[0].doc_id, "doc-7");

    let phrase = format!(
        "\"{}\"",
        doc.pages[0]
            .text
            .split_whitespace()
            .take(2)
            .collect::<Vec<_>>()
            .join(" ")
    );
    let phrase_query = parse_query(&phrase).expect("parse phrase");
    let phrase_hits = index.search(&phrase_query, 10).expect("search phrase");
    assert!(phrase_hits.iter().any(|hit| hit.doc_id == "doc-7"));
}

#[test]
fn core_text_normalization_scanned_detection_and_utf8_snippets() {
    let raw = "  Evaluación\u{0007}   técnica\r\n\r\n\r\n  ñandú  😊  ";
    let once = normalize_page_text(raw);
    let twice = normalize_page_text(&once);
    assert_eq!(once, twice, "normalize_page_text debe ser idempotente");

    assert!(is_scanned_document(10, &[0; 10]));
    assert!(!is_scanned_document(3, &[300, 300, 300]));
    assert!(!is_scanned_document(0, &[]));

    let snippet = build_snippet(&once, &["ñandú".to_owned()], 24).expect("snippet");
    assert_eq!(snippet.matched, "ñandú");
    assert!(once.is_char_boundary(once.len()));
}
