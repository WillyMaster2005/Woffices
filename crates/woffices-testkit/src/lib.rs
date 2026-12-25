//! Fixtures deterministas, corpus sintético y utilidades de benchmark para Woffices Docs.
//!
//! Este crate solo depende de `woffices-core` en tiempo de biblioteca; los tests
//! de integración y el ejemplo de benchmarks (`examples/bench.rs`) ejercitan
//! `woffices-import`, `woffices-store` y `woffices-search` vía `dev-dependencies`.

#![cfg_attr(test, allow(clippy::expect_used, clippy::unwrap_used, clippy::panic))]

pub mod bench;
pub mod corpus;
pub mod pdf;
pub mod temp;

pub use bench::{BenchStats, BudgetVerdict, format_duration};
pub use corpus::{SyntheticDoc, synthetic_docs, synthetic_extracted_document, synthetic_page_text};
pub use pdf::{
    FixtureCorpus, FixtureManifest, build_large_pdf, build_text_pdf, corrupt_pdf,
    differences_encoding_pdf, multi_operator_pdf, nested_pages_tree_pdf, rotated_page_pdf,
    scanned_pdf, shared_form_xobject_pdf, simple_3p_pdf, tj_kerning_pdf, tounicode_subset_pdf,
    unicode_pdf, zero_bytes_pdf,
};
pub use temp::TempDir;

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn generated_pdfs_are_deterministic_and_have_valid_xref_offsets() {
        let a = simple_3p_pdf();
        let b = simple_3p_pdf();
        assert_eq!(a, b);
        assert!(a.starts_with(b"%PDF-1.4\n"));
        assert!(a.ends_with(b"%%EOF\n"));

        let text = String::from_utf8_lossy(&a);
        let startxref = text
            .lines()
            .skip_while(|line| *line != "startxref")
            .nth(1)
            .and_then(|line| line.parse::<usize>().ok())
            .expect("startxref offset");
        assert_eq!(&a[startxref..startxref + 4], b"xref");

        assert!(scanned_pdf().starts_with(b"%PDF-1.4\n"));
        assert!(unicode_pdf().starts_with(b"%PDF-1.4\n"));
        assert!(zero_bytes_pdf().is_empty());
        assert!(corrupt_pdf().starts_with(b"%PDF-1.4\n"));
        assert!(build_large_pdf(50).len() > simple_3p_pdf().len());
    }

    #[test]
    fn fixture_corpus_writes_expected_files_and_cleans_up() {
        let dir_path = {
            let tmp = TempDir::new("woffices-testkit-unit").expect("temp dir");
            let manifest = FixtureCorpus::write_to(tmp.path()).expect("write fixtures");
            for pdf in manifest.pdf_files() {
                assert!(pdf.is_file(), "faltó fixture {}", pdf.display());
            }
            assert!(manifest.ignored_txt.is_file());
            assert_eq!(
                std::fs::read(&manifest.dup_a).expect("dup_a"),
                std::fs::read(&manifest.dup_b).expect("dup_b")
            );
            tmp.path().to_path_buf()
        };
        assert!(!dir_path.exists());
    }

    #[test]
    fn bench_stats_and_verdicts_compute_percentiles() {
        let mut samples: Vec<Duration> = (1..=100).map(Duration::from_millis).collect();
        let stats = BenchStats::from_samples(&mut samples).expect("stats");
        assert_eq!(stats.min, Duration::from_millis(1));
        assert_eq!(stats.p50, Duration::from_millis(50));
        assert_eq!(stats.p95, Duration::from_millis(95));
        assert_eq!(stats.p99, Duration::from_millis(99));
        assert_eq!(stats.max, Duration::from_millis(100));

        assert_eq!(
            BudgetVerdict::lower_is_better(
                Duration::from_millis(80),
                Duration::from_millis(80),
                Duration::from_millis(120)
            ),
            BudgetVerdict::Pass
        );
        assert_eq!(
            BudgetVerdict::higher_is_better(350.0, 400.0, 300.0),
            BudgetVerdict::Warn
        );
        assert_eq!(
            BudgetVerdict::higher_is_better(250.0, 400.0, 300.0),
            BudgetVerdict::Fail
        );
    }
}
