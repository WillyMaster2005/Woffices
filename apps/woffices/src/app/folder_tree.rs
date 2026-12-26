//! Construcción del árbol jerárquico compacto de carpetas importadas.

use super::*;

struct RawFolder {
    path: String,
    name: String,
    direct_count: usize,
    total_count: usize,
    children: std::collections::BTreeMap<String, RawFolder>,
}

fn path_segments(raw: &str) -> Vec<String> {
    woffices_core::strip_verbatim_prefix(raw.trim())
        .split(['\\', '/'])
        .filter(|seg| !seg.is_empty())
        .map(str::to_owned)
        .collect()
}

fn join_windows_segment(base: &str, seg: &str) -> String {
    if base.ends_with('\\') {
        format!("{base}{seg}")
    } else {
        format!("{base}\\{seg}")
    }
}

fn root_display_path(root: &Path) -> String {
    let raw = root.display().to_string();
    let stripped = woffices_core::strip_verbatim_prefix(raw.trim()).replace('/', "\\");
    let mut out = stripped;
    while out.ends_with('\\') {
        if out.len() == 3 && out.as_bytes()[1] == b':' {
            break;
        }
        out.pop();
    }
    out
}

fn flatten_folder(
    dir: RawFolder,
    depth: usize,
    is_root: bool,
    parent_path: Option<&str>,
    out: &mut Vec<woffices_ui::FolderNode>,
) {
    let mut label = dir.name;
    let mut path = dir.path;
    let mut direct_count = dir.direct_count;
    let mut children = dir.children;

    if !is_root {
        while direct_count == 0 && children.len() == 1 {
            let Some((_, child)) = children.pop_first() else {
                break;
            };
            label = format!("{label} / {}", child.name);
            path = child.path;
            direct_count = child.direct_count;
            children = child.children;
        }
    }

    let has_children = !children.is_empty();
    out.push(woffices_ui::FolderNode {
        path: path.clone(),
        label,
        depth,
        has_children,
        is_root,
        count: dir.total_count,
        parent_path: parent_path.map(str::to_owned),
    });
    for child in children.into_values() {
        flatten_folder(child, depth + 1, false, Some(&path), out);
    }
}

/// Construye el árbol plano de carpetas importadas (`[library].roots`) con PDFs.
///
/// Compacta cadenas lineales sin PDFs ni ramas intermedias (estilo VS Code
/// `compactFolders`) y solo incluye carpetas que contienen al menos un documento.
pub(super) fn build_folder_tree(
    roots: &[PathBuf],
    records: &[DocumentRecord],
) -> Vec<woffices_ui::FolderNode> {
    let mut raw_roots: Vec<(String, Vec<String>, RawFolder)> = Vec::new();
    let mut seen_keys = HashSet::new();

    for root in roots {
        let display = root_display_path(root);
        let key = woffices_core::normalize_folder_key(&display);
        if key.is_empty() || !seen_keys.insert(key.clone()) {
            continue;
        }
        let segs = path_segments(&display);
        let segs_lower: Vec<String> = segs.iter().map(|s| s.to_lowercase()).collect();
        let name = segs.last().cloned().unwrap_or_else(|| display.clone());
        let label = if name.ends_with(':') {
            format!("{name}\\")
        } else {
            name
        };
        raw_roots.push((
            key,
            segs_lower,
            RawFolder {
                path: display,
                name: label,
                direct_count: 0,
                total_count: 0,
                children: std::collections::BTreeMap::new(),
            },
        ));
    }

    // Ordenar de más profunda a más superficial para que, si dos raíces se
    // anidan, cada PDF cuelgue de la raíz más específica.
    let mut match_order: Vec<usize> = (0..raw_roots.len()).collect();
    match_order.sort_by(|&a, &b| raw_roots[b].1.len().cmp(&raw_roots[a].1.len()));

    for record in records {
        let doc_segs = path_segments(&record.path);
        if doc_segs.len() < 2 {
            continue;
        }
        let parent_segs = &doc_segs[..doc_segs.len() - 1];
        let matched = match_order.iter().copied().find(|&idx| {
            let root_segs = &raw_roots[idx].1;
            parent_segs.len() >= root_segs.len()
                && parent_segs[..root_segs.len()]
                    .iter()
                    .zip(root_segs.iter())
                    .all(|(a, b)| a.to_lowercase() == *b)
        });
        let Some(root_idx) = matched else {
            continue;
        };
        let root_len = raw_roots[root_idx].1.len();
        let root_dir = &mut raw_roots[root_idx].2;
        root_dir.total_count += 1;

        let rel = &parent_segs[root_len..];
        if rel.is_empty() {
            root_dir.direct_count += 1;
            continue;
        }

        let mut current = root_dir;
        for seg in rel {
            let next_path = join_windows_segment(&current.path, seg);
            let child_key = seg.to_lowercase();
            current = current
                .children
                .entry(child_key)
                .or_insert_with(|| RawFolder {
                    path: next_path,
                    name: seg.clone(),
                    direct_count: 0,
                    total_count: 0,
                    children: std::collections::BTreeMap::new(),
                });
            current.total_count += 1;
        }
        current.direct_count += 1;
    }

    let mut non_empty: Vec<RawFolder> = raw_roots
        .into_iter()
        .map(|(_, _, dir)| dir)
        .filter(|dir| dir.total_count > 0)
        .collect();
    non_empty.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.path.to_lowercase().cmp(&b.path.to_lowercase()))
    });

    let mut out = Vec::new();
    for dir in non_empty {
        flatten_folder(dir, 0, true, None, &mut out);
    }
    out
}
