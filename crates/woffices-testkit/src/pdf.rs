//! Generación determinista de PDFs de prueba en Rust puro (`06-calidad.md` §5).
//!
//! No se versionan PDFs binarios reales de usuarios: todos los fixtures se
//! producen byte a byte con desplazamientos `xref` exactos para pruebas de
//! importación, escaneo, extracción y límites.

use std::io;
use std::path::{Path, PathBuf};

/// Rutas de los fixtures generados en disco por [`FixtureCorpus::write_to`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FixtureManifest {
    pub root: PathBuf,
    pub simple_3p: PathBuf,
    pub unicode: PathBuf,
    pub scanned: PathBuf,
    pub corrupt: PathBuf,
    pub zero_bytes: PathBuf,
    pub dup_a: PathBuf,
    pub dup_b: PathBuf,
    pub weird_name: PathBuf,
    pub nested: PathBuf,
    pub ignored_txt: PathBuf,
}

impl FixtureManifest {
    /// Lista de todos los archivos con extensión `.pdf` (insensible a mayúsculas).
    #[must_use]
    pub fn pdf_files(&self) -> [&Path; 9] {
        [
            &self.simple_3p,
            &self.unicode,
            &self.scanned,
            &self.corrupt,
            &self.zero_bytes,
            &self.dup_a,
            &self.dup_b,
            &self.weird_name,
            &self.nested,
        ]
    }
}

/// Generador del corpus pequeño de fixtures de regresión.
pub struct FixtureCorpus;

impl FixtureCorpus {
    /// Escribe todos los fixtures deterministas dentro de `dir`.
    ///
    /// # Errors
    ///
    /// Devuelve el error de E/S si no se puede crear una subcarpeta o escribir
    /// algún archivo.
    pub fn write_to(dir: &Path) -> io::Result<FixtureManifest> {
        let nested_dir = dir.join("nested").join("subdir");
        std::fs::create_dir_all(&nested_dir)?;

        let simple_bytes = simple_3p_pdf();
        let unicode_bytes = unicode_pdf();
        let scanned_bytes = scanned_pdf();
        let corrupt_bytes = corrupt_pdf();
        let zero_bytes_data = zero_bytes_pdf();
        let dup_bytes = build_text_pdf(
            "Documento duplicado",
            &["Contenido identico para probar deduplicacion BLAKE3."],
        );
        let weird_bytes = build_text_pdf(
            "Ruta con acentos y corchetes",
            &["Archivo con espacios, ene (n), parentesis y extension en mayusculas."],
        );
        let nested_bytes = build_text_pdf(
            "Documento anidado",
            &["PDF dentro de nested/subdir para validar recorrido recursivo."],
        );

        let manifest = FixtureManifest {
            root: dir.to_path_buf(),
            simple_3p: dir.join("simple_3p.pdf"),
            unicode: dir.join("unicode.pdf"),
            scanned: dir.join("scanned.pdf"),
            corrupt: dir.join("corrupt.pdf"),
            zero_bytes: dir.join("zero_bytes.pdf"),
            dup_a: dir.join("dup_a.pdf"),
            dup_b: dir.join("dup_b.pdf"),
            weird_name: dir.join("weird name (ñ) [1].PDF"),
            nested: nested_dir.join("deep.pdf"),
            ignored_txt: dir.join("notes.txt"),
        };

        std::fs::write(&manifest.simple_3p, &simple_bytes)?;
        std::fs::write(&manifest.unicode, &unicode_bytes)?;
        std::fs::write(&manifest.scanned, &scanned_bytes)?;
        std::fs::write(&manifest.corrupt, &corrupt_bytes)?;
        std::fs::write(&manifest.zero_bytes, &zero_bytes_data)?;
        std::fs::write(&manifest.dup_a, &dup_bytes)?;
        std::fs::write(&manifest.dup_b, &dup_bytes)?;
        std::fs::write(&manifest.weird_name, &weird_bytes)?;
        std::fs::write(&manifest.nested, &nested_bytes)?;
        std::fs::write(&manifest.ignored_txt, b"no es un pdf")?;

        Ok(manifest)
    }
}

/// Caso base de 3 páginas con texto conocido.
#[must_use]
pub fn simple_3p_pdf() -> Vec<u8> {
    build_text_pdf(
        "Simple 3 Pages",
        &[
            "Primera pagina: arquitectura local-first para biblioteca de documentos.",
            "Segunda pagina: indexacion incremental con Tantivy y hash BLAKE3.",
            "Tercera pagina: lectura fluida y apariencia de papel calibrada.",
        ],
    )
}

/// PDF con acentos y eñe codificados en WinAnsiEncoding.
#[must_use]
pub fn unicode_pdf() -> Vec<u8> {
    build_text_pdf(
        "Guía de diseño español",
        &[
            "Evaluación técnica: ñ, á, é, í, ó, ú, ü, ¿preguntas?, ¡exclamaciones!.",
            "Señalización tipográfica para catálogos bibliográficos.",
        ],
    )
}

/// PDF válido de 1 página con solo una imagen RGB (sin operadores de texto).
#[must_use]
pub fn scanned_pdf() -> Vec<u8> {
    // Imagen 4x4 RGB plana (48 bytes) para que el stream sea legible y mínimo.
    let img_data = vec![220_u8; 4 * 4 * 3];
    let content = b"q 200 0 0 200 100 500 cm /Im1 Do Q\n";
    let mut objects: Vec<Vec<u8>> = Vec::new();
    objects.push(b"<< /Type /Catalog /Pages 2 0 R >>".to_vec());
    objects.push(b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec());
    objects.push(
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /XObject << /Im1 4 0 R >> >> /Contents 5 0 R >>".to_vec(),
    );
    let mut img_obj = format!(
        "<< /Type /XObject /Subtype /Image /Width 4 /Height 4 /ColorSpace /DeviceRGB /BitsPerComponent 8 /Length {} >>\nstream\n",
        img_data.len()
    )
    .into_bytes();
    img_obj.extend_from_slice(&img_data);
    img_obj.extend_from_slice(b"\nendstream");
    objects.push(img_obj);

    let mut content_obj = format!("<< /Length {} >>\nstream\n", content.len()).into_bytes();
    content_obj.extend_from_slice(content);
    content_obj.extend_from_slice(b"\nendstream");
    objects.push(content_obj);

    assemble_pdf(&objects, None)
}

/// Cabecera válida seguida de contenido truncado.
#[must_use]
pub fn corrupt_pdf() -> Vec<u8> {
    b"%PDF-1.4\n1 0 obj\n<< /Type /Catalog /Pages 2 0 R\n".to_vec()
}

/// Archivo vacío de 0 bytes.
#[must_use]
pub fn zero_bytes_pdf() -> Vec<u8> {
    Vec::new()
}

/// Genera un PDF determinista de `page_count` páginas para pruebas de carga.
#[must_use]
pub fn build_large_pdf(page_count: u32) -> Vec<u8> {
    let owned: Vec<String> = (1..=page_count)
        .map(|page| format!("Pagina {page} de {page_count}: contenido sintetico determinista."))
        .collect();
    let slices: Vec<&str> = owned.iter().map(String::as_str).collect();
    build_text_pdf("Large Synthetic PDF", &slices)
}

/// Construye un PDF 1.4 válido con una fuente Type1 Helvetica (`WinAnsiEncoding`)
/// y un objeto `/Info` con el título indicado.
#[must_use]
pub fn build_text_pdf(title: &str, pages: &[&str]) -> Vec<u8> {
    let page_list: &[&str] = if pages.is_empty() { &[""] } else { pages };

    let mut objects: Vec<Vec<u8>> = Vec::new();
    // 1: Catalog, 2: Pages, 3: Font
    objects.push(Vec::new());
    objects.push(Vec::new());
    objects.push(
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>"
            .to_vec(),
    );

    let mut kids = Vec::with_capacity(page_list.len());
    for page_text in page_list {
        let content_id = objects.len() + 1;
        let stream = format!(
            "BT /F1 12 Tf 72 760 Td ({}) Tj ET",
            escape_winansi(page_text)
        );
        let content_obj = format!(
            "<< /Length {} >>\nstream\n{stream}\nendstream",
            stream.len()
        );
        objects.push(content_obj.into_bytes());

        let page_id = objects.len() + 1;
        kids.push(format!("{page_id} 0 R"));
        let page_obj = format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 3 0 R >> >> /Contents {content_id} 0 R >>"
        );
        objects.push(page_obj.into_bytes());
    }

    let info_id = objects.len() + 1;
    let info_obj = format!("<< /Title ({}) >>", escape_winansi(title));
    objects.push(info_obj.into_bytes());

    objects[0] = b"<< /Type /Catalog /Pages 2 0 R >>".to_vec();
    objects[1] = format!(
        "<< /Type /Pages /Kids [{}] /Count {} >>",
        kids.join(" "),
        kids.len()
    )
    .into_bytes();

    assemble_pdf(&objects, Some(info_id))
}

fn assemble_pdf(objects: &[Vec<u8>], info_id: Option<usize>) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n");

    let mut offsets = Vec::with_capacity(objects.len());
    for (idx, body) in objects.iter().enumerate() {
        offsets.push(out.len());
        let obj_num = idx + 1;
        out.extend_from_slice(format!("{obj_num} 0 obj\n").as_bytes());
        out.extend_from_slice(body);
        out.extend_from_slice(b"\nendobj\n");
    }

    let xref_offset = out.len();
    let count = objects.len() + 1;
    out.extend_from_slice(format!("xref\n0 {count}\n0000000000 65535 f \n").as_bytes());
    for offset in offsets {
        out.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }

    out.extend_from_slice(format!("trailer\n<< /Size {count} /Root 1 0 R").as_bytes());
    if let Some(id) = info_id {
        out.extend_from_slice(format!(" /Info {id} 0 R").as_bytes());
    }
    out.extend_from_slice(format!(" >>\nstartxref\n{xref_offset}\n%%EOF\n").as_bytes());
    out
}

/// Escapa un texto literal PDF codificado en WinAnsi/Latin-1 básico.
fn escape_winansi(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '\\' => out.push_str(r"\\"),
            '(' => out.push_str(r"\("),
            ')' => out.push_str(r"\)"),
            '\n' | '\r' | '\t' => out.push(' '),
            ' '..='~' => out.push(ch),
            ch => {
                let code = ch as u32;
                if (0x00A0..=0x00FF).contains(&code) {
                    out.push_str(&format!("\\{code:03o}"));
                } else {
                    out.push('?');
                }
            }
        }
    }
    out
}

/// PDF de 1 página con un array `TJ` con *kerning* numérico (`[0 0 300 200]`).
#[must_use]
pub fn tj_kerning_pdf() -> Vec<u8> {
    let stream = b"BT /F1 12 Tf 50 150 Td [(Hola) -25 ( mun) 15 (do!)] TJ ET";
    single_page_pdf_with_font(
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>",
        stream,
        300,
        200,
    )
}

/// PDF de 1 página con una frase repartida en dos operadores `Tj` en la misma línea.
#[must_use]
pub fn multi_operator_pdf() -> Vec<u8> {
    let stream = b"BT /F1 12 Tf 50 150 Td (Hola ) Tj 40 0 Td (mundo) Tj ET";
    single_page_pdf_with_font(
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>",
        stream,
        300,
        200,
    )
}

/// PDF de 1 página con `/Encoding /Differences` que remapea `130 -> ntilde` y `131 -> Euro`.
#[must_use]
pub fn differences_encoding_pdf() -> Vec<u8> {
    let font = b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding << /BaseEncoding /WinAnsiEncoding /Differences [130 /ntilde 131 /Euro] >> >>";
    let stream = br"BT /F1 12 Tf 50 150 Td (a\202o \203) Tj ET";
    single_page_pdf_with_font(font, stream, 300, 200)
}

/// PDF de 1 página con fuente `Type0/CID` (`Identity-H`) y mapa `/ToUnicode` válido.
#[must_use]
pub fn tounicode_subset_pdf() -> Vec<u8> {
    let cmap = br#"/CIDInit /ProcSet findresource begin
12 dict begin
begincmap
1 begincodespacerange
<0000> <FFFF>
endcodespacerange
15 beginbfchar
<0001> <0048>
<0002> <006F>
<0003> <006C>
<0004> <0061>
<0005> <0020>
<0006> <006D>
<0007> <0075>
<0008> <006E>
<0009> <0064>
<000A> <0057>
<000B> <0066>
<000C> <0069>
<000D> <0063>
<000E> <0065>
<000F> <0073>
endbfchar
endcmap
end
end"#;
    // "Hola mundo" codificado en CIDs de 2 bytes.
    let content = b"BT /F1 12 Tf 50 150 Td <0001000200030004000500060007000800090002> Tj ET";

    let mut cmap_obj = format!("<< /Length {} >>\nstream\n", cmap.len()).into_bytes();
    cmap_obj.extend_from_slice(cmap);
    cmap_obj.extend_from_slice(b"\nendstream");

    let mut content_obj = format!("<< /Length {} >>\nstream\n", content.len()).into_bytes();
    content_obj.extend_from_slice(content);
    content_obj.extend_from_slice(b"\nendstream");

    let objects = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [6 0 R] /Count 1 >>".to_vec(),
        b"<< /Type /Font /Subtype /Type0 /BaseFont /ABCDEF+Custom /Encoding /Identity-H /DescendantFonts [4 0 R] /ToUnicode 5 0 R >>".to_vec(),
        b"<< /Type /Font /Subtype /CIDFontType2 /BaseFont /ABCDEF+Custom /DW 550 >>".to_vec(),
        cmap_obj,
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 300 200] /Resources << /Font << /F1 3 0 R >> >> /Contents 7 0 R >>".to_vec(),
        content_obj,
    ];
    assemble_pdf(&objects, None)
}

/// PDF de 2 páginas que comparten el mismo `Form XObject` (`/Fm1`).
#[must_use]
pub fn shared_form_xobject_pdf() -> Vec<u8> {
    let form_stream = b"BT /F1 12 Tf 10 10 Td (Cabecera) Tj ET";
    let page_stream = b"q 1 0 0 1 40 140 cm /Fm1 Do Q";

    let mut form_obj = format!(
        "<< /Type /XObject /Subtype /Form /BBox [0 0 120 30] /Resources << /Font << /F1 3 0 R >> >> /Length {} >>\nstream\n",
        form_stream.len()
    )
    .into_bytes();
    form_obj.extend_from_slice(form_stream);
    form_obj.extend_from_slice(b"\nendstream");

    let mut page_content = format!("<< /Length {} >>\nstream\n", page_stream.len()).into_bytes();
    page_content.extend_from_slice(page_stream);
    page_content.extend_from_slice(b"\nendstream");

    let objects = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [6 0 R 7 0 R] /Count 2 >>".to_vec(),
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_vec(),
        form_obj,
        page_content,
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 300 200] /Resources << /XObject << /Fm1 4 0 R >> >> /Contents 5 0 R >>".to_vec(),
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 300 200] /Resources << /XObject << /Fm1 4 0 R >> >> /Contents 5 0 R >>".to_vec(),
    ];
    assemble_pdf(&objects, None)
}

fn single_page_pdf_with_font(font_dict: &[u8], stream: &[u8], w: i32, h: i32) -> Vec<u8> {
    let mut content_obj = format!("<< /Length {} >>\nstream\n", stream.len()).into_bytes();
    content_obj.extend_from_slice(stream);
    content_obj.extend_from_slice(b"\nendstream");

    let page_obj = format!(
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {w} {h}] /Resources << /Font << /F1 3 0 R >> >> /Contents 4 0 R >>"
    );

    let objects = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [5 0 R] /Count 1 >>".to_vec(),
        font_dict.to_vec(),
        content_obj,
        page_obj.into_bytes(),
    ];
    assemble_pdf(&objects, None)
}

/// PDF de una página con rotación explícita (`90`, `180` o `270`).
#[must_use]
pub fn rotated_page_pdf(rotation_degrees: i32) -> Vec<u8> {
    let stream = b"BT /F1 12 Tf 40 150 Td (Rotado) Tj ET";
    let mut content_obj = format!("<< /Length {} >>\nstream\n", stream.len()).into_bytes();
    content_obj.extend_from_slice(stream);
    content_obj.extend_from_slice(b"\nendstream");

    let page_obj = format!(
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 300 200] /Rotate {rotation_degrees} /Resources << /Font << /F1 3 0 R >> >> /Contents 4 0 R >>"
    );
    let objects = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [5 0 R] /Count 1 >>".to_vec(),
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>"
            .to_vec(),
        content_obj,
        page_obj.into_bytes(),
    ];
    assemble_pdf(&objects, None)
}

/// PDF de 3 páginas con árbol `/Pages` anidado y `/MediaBox` + `/Resources` heredados.
#[must_use]
pub fn nested_pages_tree_pdf() -> Vec<u8> {
    let make_stream = |label: &str| {
        let content = format!("BT /F1 14 Tf 40 150 Td ({label}) Tj ET");
        let mut obj = format!("<< /Length {} >>\nstream\n", content.len()).into_bytes();
        obj.extend_from_slice(content.as_bytes());
        obj.extend_from_slice(b"\nendstream");
        obj
    };
    let objects = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        // Raíz con atributos heredables (/MediaBox y /Resources) y un nodo intermedio (3 0 R).
        b"<< /Type /Pages /Kids [3 0 R 8 0 R] /Count 3 /MediaBox [0 0 300 200] /Resources << /Font << /F1 4 0 R >> >> >>".to_vec(),
        b"<< /Type /Pages /Parent 2 0 R /Kids [6 0 R 7 0 R] /Count 2 >>".to_vec(),
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_vec(),
        make_stream("Pagina 1"),
        b"<< /Type /Page /Parent 3 0 R /Contents 5 0 R >>".to_vec(),
        b"<< /Type /Page /Parent 3 0 R /Contents 9 0 R >>".to_vec(),
        b"<< /Type /Page /Parent 2 0 R /Contents 10 0 R >>".to_vec(),
        make_stream("Pagina 2"),
        make_stream("Pagina 3"),
    ];
    assemble_pdf(&objects, None)
}
