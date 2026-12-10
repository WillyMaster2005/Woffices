//! Reconciliación entre el catálogo y el disco.
//!
//! Cubre RF-BIB-06 y UC-06: una pasada de reconciliación marca como faltante el
//! documento cuya ruta ya no existe, recupera por hash BLAKE3 el que se movió y
//! marca como obsoleto el que cambió de tamaño o de fecha.
//!
//! El trabajo pesado lo hace [`scan_pdf_files`](crate::scan_pdf_files); aquí solo
//! se cruza lo encontrado en disco con lo que ya guarda el catálogo.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use crate::scan::{KnownDocument, PdfCandidate, canonical_path};

/// Acción que propone la reconciliación para un documento del catálogo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReconcileAction {
    /// La ruta ya no existe y no hay un candidato único con su hash.
    Missing {
        /// Documento afectado.
        document_id: String,
    },
    /// El archivo se movió: un candidato con el mismo hash ocupa otra ruta.
    Moved {
        /// Documento afectado; conserva etiquetas y progreso.
        document_id: String,
        /// Archivo encontrado en su nueva ubicación.
        candidate: PdfCandidate,
    },
    /// La ruta existe, pero cambió el tamaño o la fecha.
    Stale {
        /// Documento afectado.
        document_id: String,
    },
}

/// Resultado de cruzar el catálogo con lo encontrado en disco.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReconcilePlan {
    /// Cambios a aplicar, en el orden del catálogo.
    pub actions: Vec<ReconcileAction>,
    /// Documentos que siguen igual.
    pub unchanged: usize,
}

/// Cruza los archivos encontrados con los documentos del catálogo.
///
/// `candidates` sale de un recorrido con hashes y `known` es el catálogo
/// completo. Un documento sin archivo se reenlaza solo si hay **exactamente un**
/// candidato con su mismo hash que ninguna otra ficha reclame; con dos o más
/// coincidencias se queda como faltante y la decisión es del usuario.
#[must_use]
pub fn plan_reconcile(candidates: &[PdfCandidate], known: &[KnownDocument]) -> ReconcilePlan {
    let mut by_path: HashMap<String, &PdfCandidate> = HashMap::with_capacity(candidates.len());
    let mut by_hash: HashMap<&str, Vec<&PdfCandidate>> = HashMap::new();
    for candidate in candidates {
        by_path.insert(canonical_path(&candidate.path), candidate);
        by_hash
            .entry(candidate.content_hash.as_str())
            .or_default()
            .push(candidate);
    }

    let known_paths: HashSet<&str> = known
        .iter()
        .map(|document| document.path.as_str())
        .collect();
    let mut plan = ReconcilePlan::default();

    for document in known {
        if let Some(candidate) = by_path.get(&document.path) {
            let changed = candidate.size_bytes != document.size_bytes
                || candidate.mtime_unix != document.mtime_unix;
            if changed {
                plan.actions.push(ReconcileAction::Stale {
                    document_id: document.id.clone(),
                });
            } else {
                plan.unchanged += 1;
            }
            continue;
        }

        // La ruta existe pero quedó fuera del recorrido (otra raíz, red, etc.).
        if Path::new(&document.path).is_file() {
            plan.unchanged += 1;
            continue;
        }

        let free = by_hash
            .get(document.content_hash.as_str())
            .map(|list| {
                list.iter()
                    .copied()
                    .filter(|candidate| {
                        let path = canonical_path(&candidate.path);
                        !known_paths.contains(path.as_str())
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();

        match free.as_slice() {
            [only] => plan.actions.push(ReconcileAction::Moved {
                document_id: document.id.clone(),
                candidate: (*only).clone(),
            }),
            _ => plan.actions.push(ReconcileAction::Missing {
                document_id: document.id.clone(),
            }),
        }
    }

    plan
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU64, Ordering};

    use super::*;
    use crate::scan::{ScanOptions, candidate_from_path, scan_pdf_files};

    static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

    /// Directorio temporal mínimo con limpieza RAII, sin dependencias externas.
    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new() -> Self {
            let unique = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "woffices-reconcile-{}-{unique}",
                std::process::id()
            ));
            std::fs::create_dir_all(&path).expect("create temp dir");
            Self { path }
        }

        fn path(&self) -> &Path {
            &self.path
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }

    fn write_pdf(dir: &Path, name: &str, body: &[u8]) -> PathBuf {
        let path = dir.join(name);
        let mut file = std::fs::File::create(&path).expect("create fixture");
        file.write_all(body).expect("write fixture");
        path
    }

    fn known(document_id: &str, candidate: &PdfCandidate) -> KnownDocument {
        KnownDocument {
            id: document_id.to_owned(),
            path: canonical_path(&candidate.path),
            content_hash: candidate.content_hash.clone(),
            size_bytes: candidate.size_bytes,
            mtime_unix: candidate.mtime_unix,
        }
    }

    #[test]
    fn a_deleted_file_becomes_missing() {
        let dir = TempDir::new();
        let file = write_pdf(dir.path(), "a.pdf", b"%PDF-1.4 a");
        let candidate = candidate_from_path(&file, u64::MAX)
            .expect("candidate")
            .expect("present");
        let record = known("doc-a", &candidate);

        std::fs::remove_file(&file).expect("delete");
        let found = scan_pdf_files(dir.path(), &ScanOptions::default()).expect("scan");
        let plan = plan_reconcile(&found, &[record]);

        assert_eq!(
            plan.actions,
            vec![ReconcileAction::Missing {
                document_id: "doc-a".to_owned()
            }]
        );
    }

    #[test]
    fn a_moved_file_is_found_by_hash() {
        let dir = TempDir::new();
        let file = write_pdf(dir.path(), "a.pdf", b"%PDF-1.4 movido");
        let candidate = candidate_from_path(&file, u64::MAX)
            .expect("candidate")
            .expect("present");
        let record = known("doc-a", &candidate);

        let moved = dir.path().join("sub");
        std::fs::create_dir(&moved).expect("subdir");
        let new_path = moved.join("renombrado.pdf");
        std::fs::rename(&file, &new_path).expect("move");

        let found = scan_pdf_files(dir.path(), &ScanOptions::default()).expect("scan");
        let plan = plan_reconcile(&found, &[record]);

        match plan.actions.as_slice() {
            [
                ReconcileAction::Moved {
                    document_id,
                    candidate,
                },
            ] => {
                assert_eq!(document_id, "doc-a");
                assert_eq!(candidate.path, new_path);
            }
            other => panic!("se esperaba un reenlace, llegó {other:?}"),
        }
    }

    #[test]
    fn two_candidates_with_the_same_hash_keep_the_document_missing() {
        let dir = TempDir::new();
        let file = write_pdf(dir.path(), "a.pdf", b"%PDF-1.4 copia");
        let candidate = candidate_from_path(&file, u64::MAX)
            .expect("candidate")
            .expect("present");
        let record = known("doc-a", &candidate);
        std::fs::remove_file(&file).expect("delete");

        write_pdf(dir.path(), "copia-1.pdf", b"%PDF-1.4 copia");
        write_pdf(dir.path(), "copia-2.pdf", b"%PDF-1.4 copia");

        let found = scan_pdf_files(dir.path(), &ScanOptions::default()).expect("scan");
        let plan = plan_reconcile(&found, &[record]);

        assert!(matches!(
            plan.actions.as_slice(),
            [ReconcileAction::Missing { .. }]
        ));
    }

    #[test]
    fn a_changed_file_becomes_stale() {
        let dir = TempDir::new();
        let file = write_pdf(dir.path(), "a.pdf", b"%PDF-1.4 antes");
        let candidate = candidate_from_path(&file, u64::MAX)
            .expect("candidate")
            .expect("present");
        let record = known("doc-a", &candidate);

        write_pdf(dir.path(), "a.pdf", b"%PDF-1.4 despues, mas largo");
        let found = scan_pdf_files(dir.path(), &ScanOptions::default()).expect("scan");
        let plan = plan_reconcile(&found, &[record]);

        assert_eq!(
            plan.actions,
            vec![ReconcileAction::Stale {
                document_id: "doc-a".to_owned()
            }]
        );
        assert_eq!(plan.unchanged, 0);
    }

    #[test]
    fn an_unchanged_library_has_no_actions() {
        let dir = TempDir::new();
        let file = write_pdf(dir.path(), "a.pdf", b"%PDF-1.4 igual");
        let candidate = candidate_from_path(&file, u64::MAX)
            .expect("candidate")
            .expect("present");

        let found = scan_pdf_files(dir.path(), &ScanOptions::default()).expect("scan");
        let plan = plan_reconcile(&found, &[known("doc-a", &candidate)]);

        assert!(plan.actions.is_empty(), "{:?}", plan.actions);
        assert_eq!(plan.unchanged, 1);
    }
}
