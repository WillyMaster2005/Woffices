//! Descubrimiento e importación de PDFs.
//!
//! Este crate recorre carpetas, calcula hashes y propone acciones de
//! importación. No conoce SQLite, Tantivy ni egui.

#![cfg_attr(test, allow(clippy::expect_used, clippy::unwrap_used, clippy::panic))]

pub mod error;
pub mod exclude;
pub mod reconcile;
pub mod scan;
pub mod watch;

pub use error::ImportError;
pub use exclude::is_excluded;
pub use reconcile::{ReconcileAction, ReconcilePlan, plan_reconcile};
pub use scan::{
    DEFAULT_MAX_FILE_BYTES, ImportAction, KnownDocument, PdfCandidate, ScanOptions,
    candidate_from_path, canonical_path, document_id_for_hash, hash_file, is_pdf, plan_import,
    scan_pdf_files, scan_pdf_files_with_known,
};
pub use watch::{DEFAULT_WATCH_DEBOUNCE, FolderWatcher, is_network_path, is_relevant_event};
