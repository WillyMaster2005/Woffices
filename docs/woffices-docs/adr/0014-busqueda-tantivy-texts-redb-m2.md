# ADR-0014: Búsqueda de texto completo con Tantivy y `texts.redb` en Rust puro (M2)

- **Estado:** Aceptada
- **Fecha:** 2026-12-16
- **Relacionada:** ADR-0011 (`catalog.redb`)

## Contexto

El hito M2 requiere extracción de texto por página, detección de documentos
escaneados (`scanned`) y búsqueda por contenido con fragmentos resaltados
(`snippets`). En el entorno de compilación `x86_64-pc-windows-gnu` sin
herramientas C (`gcc.exe` / `dlltool.exe` completos en `PATH`), las
dependencias que compilan código C/C++ nativo (`zstd-sys`, `rusqlite/bundled`)
rompen la compilación.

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

## Consecuencias

- Compilación 100 % reproducible en Windows `x86_64-pc-windows-gnu` sin
  dependencias C adicionales.
- El texto extraído queda disponible tanto para búsqueda instantánea como para
  generar fragmentos con contexto por página.
