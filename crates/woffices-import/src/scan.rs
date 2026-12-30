use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::error::ImportError;
use crate::exclude::CompiledExclude;

/// Identificador determinista de un documento a partir de su hash de contenido.
///
/// Centralizarlo evita que la planificación y la aplicación de la importación
/// usen convenciones distintas (y por tanto dupliquen registros).
#[must_use]
pub fn document_id_for_hash(content_hash: &str) -> String {
    format!("doc-{content_hash}")
}

/// Tamaño máximo por defecto de un PDF importable (2 GB, como el diseño).
pub const DEFAULT_MAX_FILE_BYTES: u64 = 2 * 1024 * 1024 * 1024;
/// Buffer de lectura para el hash.
const HASH_BUFFER_BYTES: usize = 64 * 1024;
/// Profundidad máxima del recorrido para evitar desbordar la pila.
const MAX_WALK_DEPTH: usize = 64;

/// Opciones de recorrido.
#[derive(Clone, Debug)]
pub struct ScanOptions {
    pub recursive: bool,
    pub follow_symlinks: bool,
    pub max_file_bytes: u64,
    pub exclude: Vec<String>,
}

impl Default for ScanOptions {
    fn default() -> Self {
        Self {
            recursive: true,
            follow_symlinks: false,
            max_file_bytes: DEFAULT_MAX_FILE_BYTES,
            exclude: Vec::new(),
        }
    }
}

/// PDF descubierto y ya hasheado.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PdfCandidate {
    pub path: PathBuf,
    pub size_bytes: u64,
    pub mtime_unix: i64,
    pub content_hash: String,
}

/// Documento ya presente en el catálogo, en la forma que necesita el planificador.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KnownDocument {
    pub id: String,
    pub path: String,
    pub content_hash: String,
    pub size_bytes: u64,
    pub mtime_unix: i64,
}

/// Acción propuesta para un archivo descubierto.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImportAction {
    /// Documento desconocido: se importa como primario.
    New(PdfCandidate),
    /// Mismo contenido que un documento existente.
    Duplicate {
        candidate: PdfCandidate,
        primary_id: String,
    },
    /// Ya está en el catálogo y no cambió.
    Unchanged { document_id: String },
    /// La ruta existe pero cambió el contenido o el tamaño.
    Changed {
        candidate: PdfCandidate,
        document_id: String,
    },
}

/// Recorre `root` y devuelve los PDFs dentro del presupuesto, ya hasheados.
///
/// Los errores de entradas individuales se omiten para que una carpeta
/// ilegible no aborte toda la importación; un fallo de la raíz sí se propaga.
pub fn scan_pdf_files(
    root: &Path,
    options: &ScanOptions,
) -> Result<Vec<PdfCandidate>, ImportError> {
    scan_pdf_files_with_known(root, options, &[])
}

/// Recorre `root` reutilizando el hash de `known` cuando la ruta canónica,
/// el tamaño y la fecha de modificación coinciden (evita re-hashear PDFs sin cambios).
pub fn scan_pdf_files_with_known(
    root: &Path,
    options: &ScanOptions,
    known: &[KnownDocument],
) -> Result<Vec<PdfCandidate>, ImportError> {
    if !root.is_dir() {
        return Err(ImportError::NotADirectory(root.to_path_buf()));
    }

    let known_by_path: HashMap<&str, &KnownDocument> = known
        .iter()
        .filter(|doc| !doc.content_hash.is_empty())
        .map(|doc| (doc.path.as_str(), doc))
        .collect();
    let exclude = CompiledExclude::compile(&options.exclude);
    let mut visited = HashSet::new();
    let mut candidates = Vec::new();
    let mut ctx = ScanCtx {
        options,
        known_by_path: &known_by_path,
        exclude: &exclude,
        visited: &mut visited,
        norm_buf: String::new(),
        char_buf: Vec::new(),
        candidates: &mut candidates,
    };
    collect_pdfs(root, 0, &mut ctx)?;
    candidates.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(candidates)
}

struct ScanCtx<'a> {
    options: &'a ScanOptions,
    known_by_path: &'a HashMap<&'a str, &'a KnownDocument>,
    exclude: &'a CompiledExclude,
    visited: &'a mut HashSet<PathBuf>,
    norm_buf: String,
    char_buf: Vec<char>,
    candidates: &'a mut Vec<PdfCandidate>,
}

fn collect_pdfs(dir: &Path, depth: usize, ctx: &mut ScanCtx<'_>) -> Result<(), ImportError> {
    if depth >= MAX_WALK_DEPTH {
        return Ok(());
    }

    // Evita bucles cuando el usuario habilita seguir enlaces simbólicos.
    if ctx.options.follow_symlinks {
        let canonical = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
        if !ctx.visited.insert(canonical) {
            return Ok(());
        }
    }

    let entries = std::fs::read_dir(dir).map_err(|source| ImportError::Walk {
        path: dir.to_path_buf(),
        source,
    })?;

    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            // Una entrada ilegible no debe abortar el resto del recorrido.
            Err(_) => continue,
        };
        let path = entry.path();
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        let is_symlink = file_type.is_symlink();

        if is_symlink && !ctx.options.follow_symlinks {
            continue;
        }

        // Usa `file_type()` directamente (gratis en `FindNextFileW`) para evitar
        // dos `stat` extra por archivo; solo consulta disco si sigue un enlace.
        let is_dir = if is_symlink {
            path.is_dir()
        } else {
            file_type.is_dir()
        };
        if is_dir {
            if ctx
                .exclude
                .is_excluded_with_buf(&path, true, &mut ctx.norm_buf, &mut ctx.char_buf)
            {
                continue;
            }
            if ctx.options.recursive {
                // Un subdirectorio ilegible se omite sin abortar el recorrido.
                let _ = collect_pdfs(&path, depth + 1, ctx);
            }
            continue;
        }

        let is_file = if is_symlink {
            path.is_file()
        } else {
            file_type.is_file()
        };
        if !is_file
            || !is_pdf(&path)
            || ctx
                .exclude
                .is_excluded_with_buf(&path, false, &mut ctx.norm_buf, &mut ctx.char_buf)
        {
            continue;
        }

        match candidate_from_path_with_known(&path, ctx.options.max_file_bytes, ctx.known_by_path) {
            Ok(Some(candidate)) => ctx.candidates.push(candidate),
            // Archivos demasiado grandes se omiten; la UI puede avisar después.
            Ok(None) => {}
            Err(_) => continue,
        }
    }

    Ok(())
}

/// Comprueba la extensión sin distinguir mayúsculas.
#[must_use]
pub fn is_pdf(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("pdf"))
}

/// Construye un candidato con hash; `None` si supera el límite de tamaño.
pub fn candidate_from_path(
    path: &Path,
    max_file_bytes: u64,
) -> Result<Option<PdfCandidate>, ImportError> {
    let empty = HashMap::new();
    candidate_from_path_with_known(path, max_file_bytes, &empty)
}

fn candidate_from_path_with_known(
    path: &Path,
    max_file_bytes: u64,
    known_by_path: &HashMap<&str, &KnownDocument>,
) -> Result<Option<PdfCandidate>, ImportError> {
    let metadata = std::fs::metadata(path).map_err(|source| ImportError::Metadata {
        path: path.to_path_buf(),
        source,
    })?;

    let size_bytes = metadata.len();
    if size_bytes > max_file_bytes {
        return Ok(None);
    }

    let mtime_unix = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |duration| duration.as_secs() as i64);

    let cached_hash = if known_by_path.is_empty() {
        None
    } else {
        let canon = canonical_path(path);
        known_by_path
            .get(canon.as_str())
            .filter(|doc| {
                doc.size_bytes == size_bytes
                    && doc.mtime_unix == mtime_unix
                    && !doc.content_hash.is_empty()
            })
            .map(|doc| doc.content_hash.clone())
    };
    let content_hash = match cached_hash {
        Some(hash) => hash,
        None => hash_file(path)?,
    };

    Ok(Some(PdfCandidate {
        path: path.to_path_buf(),
        size_bytes,
        mtime_unix,
        content_hash,
    }))
}

/// Calcula el BLAKE3 hexadecimal del archivo en bloques.
pub fn hash_file(path: &Path) -> Result<String, ImportError> {
    let mut file = std::fs::File::open(path).map_err(|source| ImportError::Read {
        path: path.to_path_buf(),
        source,
    })?;

    let mut hasher = blake3::Hasher::new();
    let mut buffer = vec![0u8; HASH_BUFFER_BYTES];
    loop {
        let read = file.read(&mut buffer).map_err(|source| ImportError::Read {
            path: path.to_path_buf(),
            source,
        })?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }

    Ok(hasher.finalize().to_hex().to_string())
}

/// Convierte una ruta a la forma canónica usada por el catálogo.
///
/// Resuelve enlaces simbólicos y `..` con [`std::fs::canonicalize`] y quita el
/// prefijo verbatim de Windows (`\\?\`), que no aporta nada al usuario.
#[must_use]
pub fn canonical_path(path: &Path) -> String {
    let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    woffices_core::strip_verbatim_prefix(&canonical.display().to_string())
}

/// Decide qué hacer con cada candidato respecto al catálogo actual.
///
/// `known` debe usar rutas canónicas (ver [`canonical_path`]).
#[must_use]
pub fn plan_import(candidates: &[PdfCandidate], known: &[KnownDocument]) -> Vec<ImportAction> {
    let mut actions = Vec::with_capacity(candidates.len());
    // Hash → documento primario ya planificado en esta misma pasada. Sin esto,
    // dos archivos idénticos recién copiados se añadirían dos veces.
    let mut planned_by_hash: HashMap<&str, String> = HashMap::new();

    for candidate in candidates {
        let canonical = canonical_path(&candidate.path);
        let same_path = known.iter().find(|doc| doc.path == canonical);

        if let Some(doc) = same_path {
            let action = if doc.content_hash == candidate.content_hash
                && doc.size_bytes == candidate.size_bytes
                && doc.mtime_unix == candidate.mtime_unix
            {
                ImportAction::Unchanged {
                    document_id: doc.id.clone(),
                }
            } else {
                ImportAction::Changed {
                    candidate: candidate.clone(),
                    document_id: doc.id.clone(),
                }
            };
            planned_by_hash
                .entry(candidate.content_hash.as_str())
                .or_insert_with(|| doc.id.clone());
            actions.push(action);
            continue;
        }

        let duplicate = known
            .iter()
            .find(|doc| doc.content_hash == candidate.content_hash)
            .map(|doc| doc.id.as_str())
            .or_else(|| {
                planned_by_hash
                    .get(candidate.content_hash.as_str())
                    .map(String::as_str)
            });

        match duplicate {
            Some(primary_id) => actions.push(ImportAction::Duplicate {
                candidate: candidate.clone(),
                primary_id: primary_id.to_owned(),
            }),
            None => {
                let document_id = document_id_for_hash(&candidate.content_hash);
                planned_by_hash.insert(candidate.content_hash.as_str(), document_id);
                actions.push(ImportAction::New(candidate.clone()));
            }
        }
    }

    actions
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

    /// Directorio temporal mínimo con limpieza RAII, sin dependencias externas.
    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new() -> Self {
            let unique = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir()
                .join(format!("woffices-import-{}-{unique}", std::process::id()));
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

    #[test]
    fn scans_only_pdfs_and_hashes_content() {
        let dir = TempDir::new();
        write_pdf(dir.path(), "a.pdf", b"%PDF-1.4 a");
        write_pdf(dir.path(), "B.PDF", b"%PDF-1.4 b");
        write_pdf(dir.path(), "notas.txt", b"no es pdf");
        std::fs::create_dir(dir.path().join("sub")).expect("subdir");
        write_pdf(&dir.path().join("sub"), "c.pdf", b"%PDF-1.4 c");

        let found = scan_pdf_files(dir.path(), &ScanOptions::default()).expect("scan");
        assert_eq!(found.len(), 3);
        assert!(
            found
                .iter()
                .all(|candidate| candidate.content_hash.len() == 64)
        );
    }

    #[test]
    fn hash_is_stable_and_distinguishes_content() {
        let dir = TempDir::new();
        let a = write_pdf(dir.path(), "a.pdf", b"alpha");
        let b = write_pdf(dir.path(), "b.pdf", b"beta");

        let hash_a = hash_file(&a).expect("hash a");
        assert_eq!(hash_a, hash_file(&a).expect("hash a again"));
        assert_ne!(hash_a, hash_file(&b).expect("hash b"));
    }

    #[test]
    fn skips_files_over_budget() {
        let dir = TempDir::new();
        write_pdf(dir.path(), "big.pdf", &vec![0u8; 2048]);
        let options = ScanOptions {
            max_file_bytes: 1024,
            ..ScanOptions::default()
        };
        let found = scan_pdf_files(dir.path(), &options).expect("scan");
        assert!(found.is_empty());
    }

    #[test]
    fn plans_new_unchanged_changed_and_duplicate() {
        let dir = TempDir::new();
        let existing_path = write_pdf(dir.path(), "existing.pdf", b"same");
        let changed_path = write_pdf(dir.path(), "changed.pdf", b"before");
        let duplicate_path = write_pdf(dir.path(), "copy.pdf", b"same");
        let new_path = write_pdf(dir.path(), "new.pdf", b"nuevo");

        let existing = candidate_from_path(&existing_path, u64::MAX)
            .expect("candidate")
            .expect("present");
        let changed = candidate_from_path(&changed_path, u64::MAX)
            .expect("candidate")
            .expect("present");
        let duplicate = candidate_from_path(&duplicate_path, u64::MAX)
            .expect("candidate")
            .expect("present");
        let new = candidate_from_path(&new_path, u64::MAX)
            .expect("candidate")
            .expect("present");

        let known = vec![
            KnownDocument {
                id: "doc-existing".to_owned(),
                path: canonical_path(&existing_path),
                content_hash: existing.content_hash.clone(),
                size_bytes: existing.size_bytes,
                mtime_unix: existing.mtime_unix,
            },
            KnownDocument {
                id: "doc-changed".to_owned(),
                path: canonical_path(&changed_path),
                content_hash: "hash-anterior".to_owned(),
                size_bytes: changed.size_bytes,
                mtime_unix: changed.mtime_unix,
            },
        ];

        let actions = plan_import(&[existing, changed, duplicate, new], &known);
        assert!(matches!(actions[0], ImportAction::Unchanged { .. }));
        assert!(matches!(actions[1], ImportAction::Changed { .. }));
        assert!(matches!(actions[2], ImportAction::Duplicate { .. }));
        assert!(matches!(actions[3], ImportAction::New(_)));
    }

    #[test]
    fn plans_duplicates_within_the_same_batch() {
        let dir = TempDir::new();
        let first_path = write_pdf(dir.path(), "a.pdf", b"mismo contenido");
        let second_path = write_pdf(dir.path(), "b.pdf", b"mismo contenido");

        let first = candidate_from_path(&first_path, u64::MAX)
            .expect("candidate")
            .expect("present");
        let second = candidate_from_path(&second_path, u64::MAX)
            .expect("candidate")
            .expect("present");
        let expected_id = document_id_for_hash(&first.content_hash);

        let actions = plan_import(&[first, second], &[]);
        assert!(matches!(actions[0], ImportAction::New(_)));
        match &actions[1] {
            ImportAction::Duplicate { primary_id, .. } => assert_eq!(primary_id, &expected_id),
            other => panic!("se esperaba un duplicado, llegó {other:?}"),
        }
    }

    #[test]
    fn canonical_path_resolves_and_hides_the_verbatim_prefix() {
        let dir = TempDir::new();
        let file = write_pdf(dir.path(), "a.pdf", b"%PDF-1.4 a");

        // Una ruta con `..` se resuelve antes de guardar.
        let indirect = dir.path().join("sub").join("..").join("a.pdf");
        let text = canonical_path(&indirect);

        assert!(Path::new(&text).is_absolute(), "{text}");
        assert!(!text.starts_with(r"\\?\"), "{text}");
        assert_eq!(text, canonical_path(&file));

        // La canonicalización no se pierde: solo cambia la forma de mostrarla.
        let canonical = std::fs::canonicalize(&file).expect("canonicalize");
        assert_eq!(
            text,
            canonical.display().to_string().trim_start_matches(r"\\?\")
        );
    }

    #[test]
    fn scan_pdf_files_with_known_reuses_hash_only_when_size_and_mtime_match() {
        let dir = TempDir::new();
        let file = write_pdf(dir.path(), "cached.pdf", b"%PDF-1.4 contenido estable");
        let real = candidate_from_path(&file, u64::MAX)
            .expect("candidate")
            .expect("present");
        let canon = canonical_path(&file);

        let matching = [KnownDocument {
            id: "doc-cached".to_owned(),
            path: canon.clone(),
            content_hash: "sentinel-cached-hash".to_owned(),
            size_bytes: real.size_bytes,
            mtime_unix: real.mtime_unix,
        }];
        let reused = scan_pdf_files_with_known(dir.path(), &ScanOptions::default(), &matching)
            .expect("scan");
        assert_eq!(reused.len(), 1);
        assert_eq!(reused[0].content_hash, "sentinel-cached-hash");

        let size_changed = [KnownDocument {
            size_bytes: real.size_bytes + 1,
            ..matching[0].clone()
        }];
        let rehashed_size =
            scan_pdf_files_with_known(dir.path(), &ScanOptions::default(), &size_changed)
                .expect("scan");
        assert_eq!(rehashed_size[0].content_hash, real.content_hash);

        let mtime_changed = [KnownDocument {
            mtime_unix: real.mtime_unix - 1,
            ..matching[0].clone()
        }];
        let rehashed_mtime =
            scan_pdf_files_with_known(dir.path(), &ScanOptions::default(), &mtime_changed)
                .expect("scan");
        assert_eq!(rehashed_mtime[0].content_hash, real.content_hash);

        let empty_hash = [KnownDocument {
            content_hash: String::new(),
            ..matching[0].clone()
        }];
        let rehashed_empty =
            scan_pdf_files_with_known(dir.path(), &ScanOptions::default(), &empty_hash)
                .expect("scan");
        assert_eq!(rehashed_empty[0].content_hash, real.content_hash);
    }

    #[test]
    fn rejects_missing_root() {
        let missing = PathBuf::from("C:/ruta/que/no/existe");
        assert!(matches!(
            scan_pdf_files(&missing, &ScanOptions::default()),
            Err(ImportError::NotADirectory(_))
        ));
    }
}
