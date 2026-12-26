//! Ejecutable de benchmarks locales frente a los presupuestos de `06-calidad.md` §7.
//!
//! Uso:
//!   cargo run -p woffices-testkit --example bench --release
//!   cargo run -p woffices-testkit --example bench --release -- --docs 5000 --hash-mb 100 --insert 1000

use std::error::Error;
use std::hint::black_box;
use std::io::Write;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use woffices_core::{DocumentFilter, DocumentId, SortKey, build_snippet};
use woffices_import::{ScanOptions, hash_file, plan_import, scan_pdf_files};
use woffices_search::{SearchIndex, parse_query};
use woffices_store::{CatalogStore, DocumentRecord, TextStore};
use woffices_testkit::{
    BenchStats, BudgetVerdict, FixtureCorpus, TempDir, format_duration, synthetic_docs,
    synthetic_extracted_document, synthetic_page_text,
};

struct Config {
    docs: usize,
    hash_mb: usize,
    insert_docs: usize,
    query_runs: usize,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            docs: 2_000,
            hash_mb: 100,
            insert_docs: 250,
            query_runs: 60,
        }
    }
}

fn parse_args() -> Config {
    let mut cfg = Config::default();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut idx = 0_usize;
    while idx < args.len() {
        match args[idx].as_str() {
            "--full" => {
                cfg.docs = 10_000;
                cfg.hash_mb = 100;
                cfg.insert_docs = 1_000;
                cfg.query_runs = 100;
            }
            "--quick" => {
                cfg.docs = 1_000;
                cfg.hash_mb = 32;
                cfg.insert_docs = 100;
                cfg.query_runs = 40;
            }
            "--docs" => {
                if let Some(val) = args.get(idx + 1).and_then(|s| s.parse().ok()) {
                    cfg.docs = val;
                    idx += 1;
                }
            }
            "--hash-mb" => {
                if let Some(val) = args.get(idx + 1).and_then(|s| s.parse().ok()) {
                    cfg.hash_mb = val;
                    idx += 1;
                }
            }
            "--insert" => {
                if let Some(val) = args.get(idx + 1).and_then(|s| s.parse().ok()) {
                    cfg.insert_docs = val;
                    idx += 1;
                }
            }
            _ => {}
        }
        idx += 1;
    }
    cfg
}

fn print_header() {
    println!("Woffices Docs — Benchmarks (vs docs/woffices-docs/06-calidad.md §7)");
    println!("---------------------------------------------------------------------");
    println!(
        "{:<34} {:>16} {:>16} {:>6}",
        "Benchmark", "Resultado", "Objetivo", "Estado"
    );
    println!("---------------------------------------------------------------------");
}

fn print_row(name: &str, result: &str, target: &str, verdict: BudgetVerdict) {
    println!(
        "{name:<34} {result:>16} {target:>16} {:>6}",
        verdict.label()
    );
}

fn bench_hash(tmp: &TempDir, size_mb: usize) -> Result<(), Box<dyn Error>> {
    let path = tmp.path().join("hash_payload.bin");
    let block = vec![0xA5_u8; 1024 * 1024];
    {
        let mut file = std::fs::File::create(&path)?;
        for _ in 0..size_mb {
            file.write_all(&block)?;
        }
    }
    let start = Instant::now();
    let digest = hash_file(&path)?;
    let elapsed = start.elapsed();
    black_box(digest);

    let mb_per_sec = size_mb as f64 / elapsed.as_secs_f64().max(1e-9);
    let verdict = BudgetVerdict::higher_is_better(mb_per_sec, 400.0, 300.0);
    print_row(
        &format!("blake3_hash ({size_mb} MB)"),
        &format!("{mb_per_sec:.0} MB/s"),
        ">= 400 MB/s",
        verdict,
    );
    Ok(())
}

fn bench_snippet() {
    let text = synthetic_page_text(42, 100 * 1024);
    let terms = vec!["arquitectura".to_owned(), "auditoria".to_owned()];
    let Some(stats) = BenchStats::measure(5, 100, || {
        black_box(build_snippet(&text, &terms, 240));
    }) else {
        return;
    };
    let verdict = BudgetVerdict::lower_is_better(
        stats.p95,
        Duration::from_millis(1),
        Duration::from_millis(3),
    );
    print_row(
        "snippet_100kb (p95)",
        &format_duration(stats.p95),
        "<= 1.00 ms",
        verdict,
    );
}

fn bench_filter_10k() {
    let docs = synthetic_docs(10_000);
    let filter = DocumentFilter::new()
        .with_folder(Some(r"C:\Biblioteca\Universidad".to_owned()))
        .with_search("arquitectura")
        .with_sort(SortKey::Title);
    let Some(stats) = BenchStats::measure(3, 25, || {
        black_box(filter.apply(docs.clone()));
    }) else {
        return;
    };
    let verdict = BudgetVerdict::lower_is_better(
        stats.p95,
        Duration::from_millis(30),
        Duration::from_millis(80),
    );
    print_row(
        "catalog_filter_10k (p95)",
        &format_duration(stats.p95),
        "<= 30.00 ms",
        verdict,
    );
}

fn bench_catalog_insert(tmp: &TempDir, count: usize) -> Result<(), Box<dyn Error>> {
    let store = CatalogStore::open(tmp.path().join("bench-catalog.redb"))?;
    let docs: Vec<DocumentRecord> = (0..count)
        .map(|idx| {
            DocumentRecord::new_pending(
                DocumentId::new(format!("bench-{idx:06}")),
                PathBuf::from(format!(
                    r"C:\Biblioteca\Carpeta{}\doc-{idx:06}.pdf",
                    idx % 8
                )),
                format!("{idx:064x}"),
                40_960 + idx as u64,
                0,
                "2026-12-25T10:00:00Z".to_owned(),
            )
        })
        .collect();
    let start = Instant::now();
    store.upsert_documents_batch(&docs)?;
    let elapsed = start.elapsed();
    let scaled_10k =
        Duration::from_secs_f64(elapsed.as_secs_f64() * (10_000.0 / count.max(1) as f64));
    let verdict =
        BudgetVerdict::lower_is_better(scaled_10k, Duration::from_secs(2), Duration::from_secs(3));
    print_row(
        &format!("catalog_insert_batch ({count}->10k)"),
        &format_duration(scaled_10k),
        "<= 2.00 s",
        verdict,
    );
    Ok(())
}

fn bench_search(tmp: &TempDir, docs: usize, query_runs: usize) -> Result<(), Box<dyn Error>> {
    let index = SearchIndex::open(tmp.path().join("bench-tantivy"))?;
    let idx_start = Instant::now();
    for seed in 0..docs {
        let extracted = synthetic_extracted_document(seed, 2);
        let title = extracted.metadata.title.as_deref().unwrap_or("Sin título");
        let tags = vec!["arquitectura".to_owned(), "auditoria".to_owned()];
        let pages = extracted.pages.iter().map(|p| (p.page, p.text.as_str()));
        let doc_id = format!("doc-{seed:06}");
        index.index_document(&doc_id, title, &tags, pages, false)?;
    }
    index.commit()?;
    let idx_elapsed = idx_start.elapsed();
    let docs_per_sec = docs as f64 / idx_elapsed.as_secs_f64().max(1e-9);
    print_row(
        &format!("search_index ({docs} docs, 2 pp)"),
        &format!("{docs_per_sec:.0} docs/s"),
        "info",
        BudgetVerdict::Pass,
    );

    let queries = [
        parse_query("arquitectura")?,
        parse_query("auditoria riesgo control")?,
        parse_query("\"biblioteca documento\"")?,
    ];
    let Some(stats) = BenchStats::measure(5, query_runs, || {
        for parsed in &queries {
            if let Ok(hits) = index.search(parsed, 100) {
                black_box(hits.len());
            }
        }
    }) else {
        return Ok(());
    };
    let per_query_p95 = stats.p95 / queries.len() as u32;
    let verdict = BudgetVerdict::lower_is_better(
        per_query_p95,
        Duration::from_millis(80),
        Duration::from_millis(120),
    );
    print_row(
        &format!("search_query_p95 ({docs} docs)"),
        &format_duration(per_query_p95),
        "<= 80.00 ms",
        verdict,
    );
    Ok(())
}

fn bench_rebuild_from_texts(tmp: &TempDir, docs: usize) -> Result<(), Box<dyn Error>> {
    let texts = TextStore::open(tmp.path().join("rebuild_texts.redb"))?;
    for seed in 0..docs {
        let extracted = synthetic_extracted_document(seed, 2);
        let doc_id = format!("doc-{seed:06}");
        texts.put_document(&doc_id, &extracted.pages, false, "2026-12-26T14:00:00Z")?;
    }

    let rebuild_index = SearchIndex::open(tmp.path().join("rebuild_index"))?;
    let start = Instant::now();
    let ids = texts.indexed_document_ids()?;
    for doc_id in &ids {
        let pages = texts.document_pages(doc_id)?;
        let borrowed = pages.iter().map(|(page, text)| (*page, text.as_str()));
        rebuild_index.index_document(doc_id, doc_id, &[], borrowed, false)?;
    }
    rebuild_index.commit()?;
    let elapsed = start.elapsed();
    let verdict =
        BudgetVerdict::lower_is_better(elapsed, Duration::from_secs(300), Duration::from_secs(360));
    print_row(
        &format!("index_rebuild_texts ({docs})"),
        &format_duration(elapsed),
        "<= 5 min",
        verdict,
    );
    Ok(())
}

fn bench_fixture_scan(tmp: &TempDir) -> Result<(), Box<dyn Error>> {
    let dir = tmp.path().join("fixtures");
    let _manifest = FixtureCorpus::write_to(&dir)?;
    let options = ScanOptions::default();
    let Some(stats) = BenchStats::measure(2, 10, || {
        if let Ok(found) = scan_pdf_files(&dir, &options) {
            black_box(plan_import(&found, &[]));
        }
    }) else {
        return Ok(());
    };
    print_row(
        "fixture_scan_and_plan (9 PDFs)",
        &format_duration(stats.p50),
        "info",
        BudgetVerdict::Pass,
    );
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let cfg = parse_args();
    let tmp = TempDir::new("woffices-bench")?;

    print_header();
    bench_hash(&tmp, cfg.hash_mb)?;
    bench_snippet();
    bench_filter_10k();
    bench_catalog_insert(&tmp, cfg.insert_docs)?;
    bench_search(&tmp, cfg.docs, cfg.query_runs)?;
    bench_rebuild_from_texts(&tmp, 10_000)?;
    bench_fixture_scan(&tmp)?;
    println!("---------------------------------------------------------------------");
    Ok(())
}
