//! Operaciones estructurales sobre páginas: rotar, eliminar, reordenar e insertar hoja en blanco.
//!
//! Aplana temporalmente el árbol `/Pages` hacia el nodo raíz propagando atributos
//! heredados (`/MediaBox`, `/CropBox`, `/Resources`, `/Rotate`) a cada página hoja
//! para evitar árboles `/Kids` corruptos o cajas perdidas en PDFs complejos.

use std::path::{Path, PathBuf};

use lopdf::{Dictionary, Document, Object, ObjectId, dictionary};

use crate::{EditReport, PdfEditError, backup_and_overwrite, same_path, save_atomically};

/// Operación estructural sobre las páginas de un documento PDF.
#[derive(Clone, Debug, PartialEq)]
pub enum PageOperation {
    /// Rota `page` (base 0) un múltiplo de 90° en sentido horario (o negativo antihorario).
    Rotate { page: usize, delta_degrees: i16 },
    /// Elimina `page` (base 0). Falla si es la única página restante del PDF.
    Delete { page: usize },
    /// Reordena todas las páginas según una permutación exacta de `0..total_pages`.
    Reorder { order: Vec<usize> },
    /// Inserta una página en blanco después de `after_page` (o al inicio si es `None`).
    InsertBlank {
        after_page: Option<usize>,
        width: f32,
        height: f32,
    },
}

/// Aplica operaciones de página y guarda en una copia nueva (`source != target`).
pub fn apply_page_operations(
    source: &Path,
    target: &Path,
    operations: &[PageOperation],
) -> Result<EditReport, PdfEditError> {
    if operations.is_empty() {
        return Err(PdfEditError::InvalidOperation {
            detail: "no hay operaciones de página para aplicar".to_owned(),
        });
    }
    if same_path(source, target) {
        return Err(PdfEditError::InvalidOperation {
            detail: "el destino debe ser distinto al original; usa sobrescritura con respaldo"
                .to_owned(),
        });
    }

    let mut doc = Document::load(source).map_err(|detail| PdfEditError::Read {
        path: source.to_path_buf(),
        detail,
    })?;
    apply_page_operations_to_doc(&mut doc, operations)?;
    save_atomically(&mut doc, target)?;

    Ok(EditReport {
        output: target.to_path_buf(),
        operations_applied: operations.len(),
        redactions_applied: 0,
    })
}

/// Aplica operaciones de página creando primero un respaldo `.bak` único y
/// sobrescribiendo el archivo original de forma atómica.
pub fn apply_page_operations_overwrite(
    source: &Path,
    operations: &[PageOperation],
) -> Result<(EditReport, PathBuf), PdfEditError> {
    if operations.is_empty() {
        return Err(PdfEditError::InvalidOperation {
            detail: "no hay operaciones de página para aplicar".to_owned(),
        });
    }

    let mut doc = Document::load(source).map_err(|detail| PdfEditError::Read {
        path: source.to_path_buf(),
        detail,
    })?;
    apply_page_operations_to_doc(&mut doc, operations)?;
    let backup = backup_and_overwrite(&mut doc, source)?;

    Ok((
        EditReport {
            output: source.to_path_buf(),
            operations_applied: operations.len(),
            redactions_applied: 0,
        },
        backup,
    ))
}

/// Parsea una especificación de páginas en base 1 (p. ej. `"1-3, 5, 7-9"`)
/// y devuelve índices base 0 deduplicados en el orden indicado.
pub fn parse_page_range(spec: &str, total_pages: usize) -> Result<Vec<usize>, PdfEditError> {
    if total_pages == 0 {
        return Err(PdfEditError::InvalidOperation {
            detail: "el documento no tiene páginas".to_owned(),
        });
    }
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return Err(PdfEditError::InvalidOperation {
            detail: "indica al menos una página o rango (p. ej. 1-3, 5)".to_owned(),
        });
    }

    let mut result = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for part in trimmed.split(',') {
        let token = part.trim();
        if token.is_empty() {
            return Err(PdfEditError::InvalidOperation {
                detail: format!("rango vacío cerca de '{spec}'"),
            });
        }
        if let Some((start_s, end_s)) = token.split_once('-') {
            let start =
                start_s
                    .trim()
                    .parse::<usize>()
                    .map_err(|_| PdfEditError::InvalidOperation {
                        detail: format!("número de página inválido: '{token}'"),
                    })?;
            let end =
                end_s
                    .trim()
                    .parse::<usize>()
                    .map_err(|_| PdfEditError::InvalidOperation {
                        detail: format!("número de página inválido: '{token}'"),
                    })?;
            if start == 0 || end == 0 || start > total_pages || end > total_pages {
                return Err(PdfEditError::InvalidOperation {
                    detail: format!("el rango '{token}' está fuera de las páginas 1-{total_pages}"),
                });
            }
            if start > end {
                return Err(PdfEditError::InvalidOperation {
                    detail: format!("el rango '{token}' está invertido"),
                });
            }
            for page_1 in start..=end {
                let idx = page_1 - 1;
                if seen.insert(idx) {
                    result.push(idx);
                }
            }
        } else {
            let page_1 = token
                .parse::<usize>()
                .map_err(|_| PdfEditError::InvalidOperation {
                    detail: format!("número de página inválido: '{token}'"),
                })?;
            if page_1 == 0 || page_1 > total_pages {
                return Err(PdfEditError::InvalidOperation {
                    detail: format!("la página {page_1} está fuera del rango 1-{total_pages}"),
                });
            }
            let idx = page_1 - 1;
            if seen.insert(idx) {
                result.push(idx);
            }
        }
    }

    if result.is_empty() {
        return Err(PdfEditError::InvalidOperation {
            detail: "no se seleccionó ninguna página".to_owned(),
        });
    }
    Ok(result)
}

/// Extrae las páginas `pages` (base 0) de `source` a un PDF nuevo en `target`.
pub fn extract_pages(
    source: &Path,
    target: &Path,
    pages: &[usize],
) -> Result<EditReport, PdfEditError> {
    if pages.is_empty() {
        return Err(PdfEditError::InvalidOperation {
            detail: "no hay páginas seleccionadas para extraer".to_owned(),
        });
    }
    if same_path(source, target) {
        return Err(PdfEditError::InvalidOperation {
            detail: "el archivo de destino debe ser distinto al original".to_owned(),
        });
    }

    let mut doc = Document::load(source).map_err(|detail| PdfEditError::Read {
        path: source.to_path_buf(),
        detail,
    })?;
    let (pages_id, kids) = flatten_pages_tree(&mut doc)?;
    let mut selected = Vec::with_capacity(pages.len());
    for &idx in pages {
        let page_id = *kids
            .get(idx)
            .ok_or(PdfEditError::MissingPage { page: idx })?;
        selected.push(page_id);
    }

    let count = i64::try_from(selected.len()).map_err(|_| PdfEditError::InvalidOperation {
        detail: "demasiadas páginas para extraer".to_owned(),
    })?;
    let pages_dict = doc
        .get_object_mut(pages_id)
        .and_then(Object::as_dict_mut)
        .map_err(|_| PdfEditError::InvalidOperation {
            detail: "no se encontró el nodo raíz /Pages".to_owned(),
        })?;
    pages_dict.set(
        "Kids",
        Object::Array(selected.into_iter().map(Object::Reference).collect()),
    );
    pages_dict.set("Count", Object::Integer(count));
    doc.prune_objects();
    save_atomically(&mut doc, target)?;

    Ok(EditReport {
        output: target.to_path_buf(),
        operations_applied: pages.len(),
        redactions_applied: 0,
    })
}

/// Une dos o más PDFs en orden en un archivo nuevo `target`.
pub fn merge_pdfs(sources: &[PathBuf], target: &Path) -> Result<EditReport, PdfEditError> {
    if sources.len() < 2 {
        return Err(PdfEditError::InvalidOperation {
            detail: "selecciona al menos dos archivos PDF para unir".to_owned(),
        });
    }
    for src in sources {
        if same_path(src, target) {
            return Err(PdfEditError::InvalidOperation {
                detail: "el archivo de destino debe ser distinto a los archivos de origen"
                    .to_owned(),
            });
        }
    }

    let mut merged = Document::with_version("1.5");
    let merged_pages_id: ObjectId = (1, 0);
    let merged_catalog_id: ObjectId = (2, 0);
    let mut next_id: u32 = 3;
    let mut merged_kids: Vec<Object> = Vec::new();

    for src in sources {
        let mut doc = Document::load(src).map_err(|detail| PdfEditError::Read {
            path: src.clone(),
            detail,
        })?;
        doc.renumber_objects_with(next_id);
        next_id = doc.max_id.saturating_add(1).max(next_id.saturating_add(1));

        let old_catalog_id = doc.trailer.get(b"Root").and_then(Object::as_reference).ok();
        let (old_pages_id, kids) = flatten_pages_tree(&mut doc)?;
        for &kid_id in &kids {
            if let Ok(dict) = doc.get_object_mut(kid_id).and_then(Object::as_dict_mut) {
                dict.set("Parent", Object::Reference(merged_pages_id));
            }
            merged_kids.push(Object::Reference(kid_id));
        }
        doc.objects.remove(&old_pages_id);
        if let Some(cat_id) = old_catalog_id {
            doc.objects.remove(&cat_id);
        }
        merged.objects.extend(doc.objects);
    }

    merged.max_id = next_id.saturating_sub(1);
    let count = i64::try_from(merged_kids.len()).map_err(|_| PdfEditError::InvalidOperation {
        detail: "demasiadas páginas al unir los documentos".to_owned(),
    })?;
    let total_pages = merged_kids.len();
    merged.objects.insert(
        merged_pages_id,
        Object::Dictionary(dictionary! {
            "Type" => "Pages",
            "Kids" => Object::Array(merged_kids),
            "Count" => Object::Integer(count),
        }),
    );
    merged.objects.insert(
        merged_catalog_id,
        Object::Dictionary(dictionary! {
            "Type" => "Catalog",
            "Pages" => Object::Reference(merged_pages_id),
        }),
    );
    merged
        .trailer
        .set("Root", Object::Reference(merged_catalog_id));
    save_atomically(&mut merged, target)?;

    Ok(EditReport {
        output: target.to_path_buf(),
        operations_applied: total_pages,
        redactions_applied: 0,
    })
}

#[derive(Clone, Default)]
struct InheritedPageProps {
    media_box: Option<Object>,
    crop_box: Option<Object>,
    resources: Option<Object>,
    rotate: Option<Object>,
}

impl InheritedPageProps {
    fn merged_with(&self, dict: &Dictionary) -> Self {
        Self {
            media_box: dict
                .get(b"MediaBox")
                .ok()
                .cloned()
                .or_else(|| self.media_box.clone()),
            crop_box: dict
                .get(b"CropBox")
                .ok()
                .cloned()
                .or_else(|| self.crop_box.clone()),
            resources: dict
                .get(b"Resources")
                .ok()
                .cloned()
                .or_else(|| self.resources.clone()),
            rotate: dict
                .get(b"Rotate")
                .ok()
                .cloned()
                .or_else(|| self.rotate.clone()),
        }
    }
}

fn apply_page_operations_to_doc(
    doc: &mut Document,
    operations: &[PageOperation],
) -> Result<(), PdfEditError> {
    let (pages_id, mut kids) = flatten_pages_tree(doc)?;
    for op in operations {
        match op {
            PageOperation::Rotate {
                page,
                delta_degrees,
            } => {
                if delta_degrees % 90 != 0 {
                    return Err(PdfEditError::InvalidOperation {
                        detail: "la rotación debe ser un múltiplo de 90 grados".to_owned(),
                    });
                }
                let page_id = *kids
                    .get(*page)
                    .ok_or(PdfEditError::MissingPage { page: *page })?;
                let dict = doc
                    .get_object_mut(page_id)
                    .and_then(Object::as_dict_mut)
                    .map_err(|_| PdfEditError::MissingPage { page: *page })?;
                let current = dict.get(b"Rotate").and_then(Object::as_i64).unwrap_or(0);
                let next = (current + i64::from(*delta_degrees)).rem_euclid(360);
                dict.set("Rotate", Object::Integer(next));
            }
            PageOperation::Delete { page } => {
                if kids.len() <= 1 {
                    return Err(PdfEditError::InvalidOperation {
                        detail: "no se puede eliminar la única página del documento".to_owned(),
                    });
                }
                if *page >= kids.len() {
                    return Err(PdfEditError::MissingPage { page: *page });
                }
                kids.remove(*page);
            }
            PageOperation::Reorder { order } => {
                if order.len() != kids.len() {
                    return Err(PdfEditError::InvalidOperation {
                        detail: "el nuevo orden no coincide con el número de páginas".to_owned(),
                    });
                }
                let mut seen = vec![false; kids.len()];
                let mut reordered = Vec::with_capacity(kids.len());
                for &idx in order {
                    if idx >= kids.len() || seen[idx] {
                        return Err(PdfEditError::InvalidOperation {
                            detail: "el nuevo orden de páginas no es una permutación válida"
                                .to_owned(),
                        });
                    }
                    seen[idx] = true;
                    reordered.push(kids[idx]);
                }
                kids = reordered;
            }
            PageOperation::InsertBlank {
                after_page,
                width,
                height,
            } => {
                if !width.is_finite() || !height.is_finite() || *width <= 0.0 || *height <= 0.0 {
                    return Err(PdfEditError::InvalidOperation {
                        detail: "las dimensiones de la página en blanco deben ser positivas"
                            .to_owned(),
                    });
                }
                let insert_at = after_page.map_or(0, |p| p.saturating_add(1).min(kids.len()));
                let blank_dict = dictionary! {
                    "Type" => "Page",
                    "Parent" => Object::Reference(pages_id),
                    "MediaBox" => vec![
                        Object::Real(0.0),
                        Object::Real(0.0),
                        Object::Real(*width),
                        Object::Real(*height),
                    ],
                    "Resources" => Dictionary::new(),
                };
                let blank_id = doc.add_object(Object::Dictionary(blank_dict));
                kids.insert(insert_at, blank_id);
            }
        }
    }

    let count = i64::try_from(kids.len()).map_err(|_| PdfEditError::InvalidOperation {
        detail: "demasiadas páginas en el documento".to_owned(),
    })?;
    let pages_dict = doc
        .get_object_mut(pages_id)
        .and_then(Object::as_dict_mut)
        .map_err(|_| PdfEditError::InvalidOperation {
            detail: "no se encontró el nodo raíz /Pages".to_owned(),
        })?;
    pages_dict.set(
        "Kids",
        Object::Array(kids.into_iter().map(Object::Reference).collect()),
    );
    pages_dict.set("Count", Object::Integer(count));
    doc.prune_objects();
    Ok(())
}

fn flatten_pages_tree(doc: &mut Document) -> Result<(ObjectId, Vec<ObjectId>), PdfEditError> {
    let catalog = doc.catalog().map_err(|_| PdfEditError::InvalidOperation {
        detail: "el PDF no contiene un catálogo válido".to_owned(),
    })?;
    let pages_id = catalog
        .get(b"Pages")
        .and_then(Object::as_reference)
        .map_err(|_| PdfEditError::InvalidOperation {
            detail: "el catálogo no referencia un árbol /Pages".to_owned(),
        })?;

    let mut leaves: Vec<(ObjectId, InheritedPageProps)> = Vec::new();
    let mut visited = Vec::new();
    collect_page_leaves(
        doc,
        pages_id,
        &InheritedPageProps::default(),
        &mut visited,
        &mut leaves,
    )?;
    if leaves.is_empty() {
        return Err(PdfEditError::InvalidOperation {
            detail: "el documento no contiene páginas editables".to_owned(),
        });
    }

    let mut kids = Vec::with_capacity(leaves.len());
    for (leaf_id, props) in leaves {
        let dict = doc
            .get_object_mut(leaf_id)
            .and_then(Object::as_dict_mut)
            .map_err(|_| PdfEditError::InvalidOperation {
                detail: "no se pudo acceder a un nodo /Page".to_owned(),
            })?;
        dict.set("Parent", Object::Reference(pages_id));
        if !dict.has(b"MediaBox")
            && let Some(mb) = props.media_box
        {
            dict.set("MediaBox", mb);
        }
        if !dict.has(b"CropBox")
            && let Some(cb) = props.crop_box
        {
            dict.set("CropBox", cb);
        }
        if !dict.has(b"Resources")
            && let Some(res) = props.resources
        {
            dict.set("Resources", res);
        }
        if !dict.has(b"Rotate")
            && let Some(rot) = props.rotate
        {
            dict.set("Rotate", rot);
        }
        kids.push(leaf_id);
    }

    Ok((pages_id, kids))
}

fn collect_page_leaves(
    doc: &Document,
    node_id: ObjectId,
    inherited: &InheritedPageProps,
    visited: &mut Vec<ObjectId>,
    out: &mut Vec<(ObjectId, InheritedPageProps)>,
) -> Result<(), PdfEditError> {
    if visited.contains(&node_id) {
        return Err(PdfEditError::InvalidOperation {
            detail: "el árbol /Pages contiene un ciclo".to_owned(),
        });
    }
    visited.push(node_id);

    let dict = doc
        .get_object(node_id)
        .and_then(Object::as_dict)
        .map_err(|_| PdfEditError::InvalidOperation {
            detail: "nodo /Pages o /Page inválido".to_owned(),
        })?;
    let merged = inherited.merged_with(dict);
    let node_type = dict.get(b"Type").and_then(Object::as_name).ok();
    match node_type {
        Some(b"Pages") => {
            let kids = dict.get(b"Kids").and_then(Object::as_array).map_err(|_| {
                PdfEditError::InvalidOperation {
                    detail: "un nodo /Pages carece de /Kids".to_owned(),
                }
            })?;
            for kid in kids {
                let kid_id = kid
                    .as_reference()
                    .map_err(|_| PdfEditError::InvalidOperation {
                        detail: "entrada /Kids no es una referencia indirecta".to_owned(),
                    })?;
                collect_page_leaves(doc, kid_id, &merged, visited, out)?;
            }
        }
        Some(b"Page") => out.push((node_id, merged)),
        _ => {
            if dict.has(b"Kids") {
                let kids = dict.get(b"Kids").and_then(Object::as_array).map_err(|_| {
                    PdfEditError::InvalidOperation {
                        detail: "un nodo /Pages carece de /Kids".to_owned(),
                    }
                })?;
                for kid in kids {
                    let kid_id =
                        kid.as_reference()
                            .map_err(|_| PdfEditError::InvalidOperation {
                                detail: "entrada /Kids no es una referencia indirecta".to_owned(),
                            })?;
                    collect_page_leaves(doc, kid_id, &merged, visited, out)?;
                }
            } else {
                out.push((node_id, merged));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_pdf(labels: &[&str]) -> Vec<u8> {
        let mut doc = Document::with_version("1.5");
        let pages_id = doc.new_object_id();
        let font_id = doc.add_object(dictionary! {
            "Type" => "Font",
            "Subtype" => "Type1",
            "BaseFont" => "Helvetica",
        });
        let mut kids = Vec::with_capacity(labels.len());
        for label in labels {
            let content = format!("BT /F1 12 Tf 40 150 Td ({label}) Tj ET");
            let cid = doc.add_object(lopdf::Stream::new(Dictionary::new(), content.into_bytes()));
            let pid = doc.add_object(dictionary! {
                "Type" => "Page",
                "Parent" => Object::Reference(pages_id),
                "MediaBox" => vec![0.into(), 0.into(), 300.into(), 200.into()],
                "Resources" => dictionary! { "Font" => dictionary! { "F1" => Object::Reference(font_id) } },
                "Contents" => Object::Reference(cid),
            });
            kids.push(Object::Reference(pid));
        }
        let count = kids.len() as i64;
        doc.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages",
                "Kids" => Object::Array(kids),
                "Count" => Object::Integer(count),
            }),
        );
        let catalog_id = doc.add_object(dictionary! {
            "Type" => "Catalog",
            "Pages" => Object::Reference(pages_id),
        });
        doc.trailer.set("Root", Object::Reference(catalog_id));
        let mut out = Vec::new();
        doc.save_to(&mut out).expect("save test pdf");
        out
    }

    #[test]
    fn parse_page_range_handles_valid_and_invalid_specs() {
        assert_eq!(
            parse_page_range("1-3, 5, 2", 6).expect("valid"),
            vec![0, 1, 2, 4]
        );
        assert_eq!(
            parse_page_range("4, 1-2", 4).expect("reordered"),
            vec![3, 0, 1]
        );
        assert!(parse_page_range("", 5).is_err());
        assert!(parse_page_range("0", 5).is_err());
        assert!(parse_page_range("6", 5).is_err());
        assert!(parse_page_range("4-2", 5).is_err());
        assert!(parse_page_range("1, abc", 5).is_err());
    }

    #[test]
    fn extract_pages_and_merge_pdfs_produce_valid_outputs() {
        let dir = std::env::temp_dir().join(format!("woffices-pages-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");

        let a = dir.join("a.pdf");
        let b = dir.join("b.pdf");
        let extracted = dir.join("extracted.pdf");
        let merged = dir.join("merged.pdf");
        std::fs::write(&a, test_pdf(&["A1", "A2", "A3"])).expect("write a");
        std::fs::write(&b, test_pdf(&["B1", "B2"])).expect("write b");

        let ex_report = extract_pages(&a, &extracted, &[2, 0]).expect("extract");
        assert_eq!(ex_report.operations_applied, 2);
        let ex_doc = Document::load(&extracted).expect("reload extracted");
        assert_eq!(ex_doc.get_pages().len(), 2);
        let p0_raw = ex_doc
            .get_page_content(*ex_doc.get_pages().get(&1).expect("p1"))
            .expect("content 0");
        assert!(String::from_utf8_lossy(&p0_raw).contains("(A3)"));

        let mg_report = merge_pdfs(&[a, b], &merged).expect("merge");
        assert_eq!(mg_report.operations_applied, 5);
        let mg_doc = Document::load(&merged).expect("reload merged");
        let mg_pages = mg_doc.get_pages();
        assert_eq!(mg_pages.len(), 5);
        let p4_raw = mg_doc
            .get_page_content(*mg_pages.get(&5).expect("p5"))
            .expect("content 4");
        assert!(String::from_utf8_lossy(&p4_raw).contains("(B2)"));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
