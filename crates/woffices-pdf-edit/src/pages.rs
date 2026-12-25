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
