# ADR-0014 — Búsqueda full-text con Tantivy y `texts.redb` en Rust puro (M2)

- **Estado:** Aceptada
- **Fecha:** 2026-12-16
- **Relacionada:** ADR-0011 (`catalog.redb`)
- **Reemplaza a:** [ADR-0010](README.md#adr-0010--texto-en-sqlite-índice-en-tantivy) en el almacén del texto y la compresión

## Contexto

El hito M2 requiere extracción de texto por página, detección de documentos
escaneados (`scanned`) y búsqueda por contenido con fragmentos resaltados
(`snippets`). En el entorno de compilación `x86_64-pc-windows-gnu` sin
herramientas C (`gcc.exe` / `dlltool.exe` completos en `PATH`), las
dependencias que compilan código C/C++ nativo (`zstd-sys`, `rusqlite/bundled`)
rompen la compilación.

[ADR-0010](README.md#adr-0010--texto-en-sqlite-índice-en-tantivy) decide guardar
el texto normalizado por página, comprimido con zstd, en `texts.db` (SQLite), e
indexarlo en Tantivy sin almacenar el cuerpo. La decisión de Tantivy por página
y el resaltado sin cuerpo en el índice (ADR-0003 y ADR-0010) se mantienen. El
cambio afecta al almacén del texto y a su compresión: ni SQLite ni zstd se
pueden compilar en el entorno `x86_64-pc-windows-gnu` actual.

## Decisión

1. **Almacén de texto (`crates/woffices-store/src/texts.rs`):** Se guarda el
   texto normalizado por página en `texts.redb` usando `redb` y compresión
   `lz4_flex` en Rust puro, manteniendo el esquema del catálogo (`catalog.redb`)
   desacoplado de blobs grandes.
2. **Índice invertido (`crates/woffices-search`):** Se utiliza `tantivy` 0.27
   con `default-features = false` y las características `["mmap", "stopwords",
   "lz4-compression", "stemmer"]`, evitando `zstd-sys`.
3. **Resaltado sin HTML:** Los fragmentos (`TextSnippet`) devuelven rangos de
   bytes/caracteres que `woffices-ui` pinta con `egui::text::LayoutJob`.

Lo demás de ADR-0010 sigue vigente: una entrada por página en Tantivy sin
almacenar el cuerpo, snippets construidos en `core` desde el almacén de texto,
y reconstrucción del índice sin abrir los PDFs. `texts.redb` sustituye a
`texts.db` y `lz4_flex` sustituye a zstd.

## Consecuencias

- Compilación 100 % reproducible en Windows `x86_64-pc-windows-gnu` sin
  dependencias C adicionales.
- El texto extraído queda disponible tanto para búsqueda instantánea como para
  generar fragmentos con contexto por página.
- Igual que en ADR-0010, hay dos almacenes que mantener consistentes
  (`catalog.redb` y `texts.redb`), y los snippets se construyen en nuestro
  código.
- El formato de `texts.redb` es propio y no es compatible con `texts.db`; un
  cambio futuro de almacén necesita un exportador/importador, como en ADR-0011.

## Alternativas

- **SQLite + zstd (ADR-0010):** conserva el diseño original, pero exige un
  compilador C (`rusqlite/bundled` y `zstd-sys`) que no está disponible en la
  toolchain `x86_64-pc-windows-gnu` usada para compilar y publicar.
- **`tantivy` con `zstd-compression`:** almacena el cuerpo en el índice; añade
  `zstd-sys` y duplica el texto, lo que hace la reconstrucción más lenta y más
  grande el índice.
- **SQLite FTS5:** ya era el plan B de ADR-0003; se descarta por la misma
  dependencia de compilador C.
- **Archivos `.txt` por página:** evitan la base de datos, pero añaden muchos
  archivos y gestión de inodos y limpieza.

## Relación con ADR-0010

Esta ADR reemplaza a ADR-0010 solo en el medio: el texto por página pasa de
`texts.db` con zstd a `texts.redb` con `lz4_flex`. El índice Tantivy por página,
la ausencia de cuerpo en el índice, los snippets construidos en `core` y la
reconstrucción sin PDFium se mantienen tal como los describe ADR-0010. Si el
entorno de compilación recupera un compilador C, se puede revisar la vuelta a
SQLite; mientras tanto, `texts.redb` es el almacén vigente.
