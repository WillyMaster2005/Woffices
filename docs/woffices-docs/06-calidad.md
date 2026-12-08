# 06 — Calidad

## 1. Objetivo y política

La calidad se prioriza por **riesgo**: PDFium es código C++ que procesa entrada no confiable; SQLite y Tantivy son maduros pero pueden corromperse; la UI debe mantenerse fluida. Cada riesgo tiene una prueba o un mecanismo de contención asociado.

Reglas:

- Ninguna funcionalidad se considera terminada sin pruebas automatizadas y criterio de aceptación verificado.
- Los presupuestos de rendimiento son parte de la definición de terminado, no un pulido posterior.
- Un fallo reproducible de PDFium se convierte en *fixture* y en caso de prueba de regresión.
- El CI es la fuente de verdad: si no pasa en CI, no existe.

## 2. Mapa riesgo → verificación

| Riesgo | Verificación |
| :--- | :--- |
| PDF corrupto o malicioso | Fuzzing + fixtures + contención de pánicos + límites |
| Contención del worker PDFium | Benchmark de render durante ingesta |
| Índice/catálogo desincronizado | Pruebas de reconciliación y reconstrucción |
| Pérdida de progreso | Pruebas de reanudación tras cierre simulado |
| Búsqueda lenta | Benchmark con 50k/100k documentos |
| UI con jank | `egui_kittest` + perfil de frame |
| Regresión visual | Snapshots de UI y de tokens de color |
| Migración de datos rota | Pruebas de migración desde cada versión |
| Consulta malformada | `proptest` + fuzzing del parser |

## 3. Pirámide de pruebas

| Nivel | Herramienta | Alcance | Objetivo |
| :--- | :--- | :--- | :--- |
| Unitario | `cargo test` | Value objects, parser, snippets, normalización, filtros, estados | Rápido, determinista, sin I/O |
| Propiedades | `proptest` | Parser, normalización, rutas, snippets | Casos límite no imaginados |
| Integración | `cargo test` + `tempfile` | Store, search, import, PDF con fixtures | Contratos reales |
| Contrato | `cargo test` | Puertos vs. mocks e implementaciones | Consistencia entre adaptadores |
| UI | `egui_kittest` | Flujos de biblioteca y lector | Interacción y snapshots |
| Extremo a extremo | `assert_cmd` | Binario completo con `--data-dir` temporal | Arranque, importación, búsqueda, cierre |
| Carga | `criterion` | Indexado, consulta, render, hash | Presupuestos numéricos |
| Fuzzing | `cargo-fuzz` | Extracción PDFium, parser, normalizador | Robustez ante entrada hostil |

### 3.1 Cobertura mínima

| Crate | Cobertura de líneas | Cobertura de ramas |
| :--- | :--- | :--- |
| `woffices-core` | ≥ 90 % | ≥ 80 % |
| `woffices-store` | ≥ 85 % | ≥ 75 % |
| `woffices-search` | ≥ 80 % | ≥ 70 % |
| `woffices-import` | ≥ 80 % | ≥ 70 % |
| `woffices-pdf` | ≥ 60 % (FFI difícil de cubrir) | — |
| `woffices-ui` | ≥ 50 % + snapshots de flujos clave | — |
| Global | ≥ 70 % | — |

Se mide con `cargo-llvm-cov`; el umbral se aplica como *warning* bloqueante en PR para los crates críticos.

## 4. Pruebas por crate

### 4.1 `woffices-core`

- `DocumentId`/`ContentHash`: serialización, orden, igualdad.
- Transiciones válidas e inválidas de `DocumentStatus` (tabla de verdad).
- `build_snippet`: ventana centrada, términos al inicio/fin, Unicode, sin términos, texto vacío, no corta caracteres multibyte.
- Normalización: NFC, espacios, controles, saltos de párrafo, idempotencia.
- Validación de etiquetas, consultas y progreso.
- `proptest`: normalización idempotente; snippet siempre devuelve límites UTF-8 válidos; parser no entra en pánico.

### 4.2 `woffices-store`

- Migraciones desde cero y desde cada versión anterior (fixtures SQL).
- CRUD de documentos, etiquetas, favoritos y progreso.
- Restricciones: ruta única, etiqueta única sin distinguir mayúsculas, color válido.
- Transacciones: rollback ante error; lote de 200 mutaciones.
- Concurrencia: lector mientras escribe (WAL); `busy_timeout`.
- `texts.db`: escritura/lectura zstd, página inexistente, documento borrado.
- Recuperación tras cierre simulado (reabrir y verificar `pages_done`).
- `quick_check`/`integrity_check` con base dañada (fixture truncado).

### 4.3 `woffices-search`

- Crear índice temporal, indexar 3 documentos, buscar y agrupar por documento.
- Boosts de título y etiquetas.
- Filtros `tag:`, `is:`, `after:`/`before:`.
- Frases entre comillas y términos múltiples.
- Consulta vacía, solo filtros, sintaxis inválida (posición del error).
- Idempotencia de `index_document` (no duplica páginas).
- `begin_rebuild` + `finish` intercambia el índice; `cancel` deja el anterior intacto.
- Índice corrupto: detectar y marcar `degraded`.

### 4.4 `woffices-import`

- Walk con exclusiones glob y symlinks deshabilitados.
- Deduplicación por hash y promoción de duplicado al borrar el primario.
- Reconciliación: nuevo, modificado, borrado, movido, múltiples candidatos.
- Cancelación entre archivos y páginas.
- Reanudación tras reinicio.
- Errores por archivo no abortan el lote.

### 4.5 `woffices-pdf`

- Metadatos de PDFs fixture (páginas, título, autor).
- Extracción de texto: documento normal, Unicode, escaneado (sin texto), cifrado (error `Encrypted`).
- Render: dimensiones, formato de píxel, checksum perceptual estable por versión de PDFium.
- Filtros de color: matrices conocidas, clamp, LUT de 256 entradas.
- Límites: archivo > 2 GB (simulado), páginas > 10 000, raster > 8192 px.
- Contención: PDF truncado devuelve `CorruptPdf`, no pánico.

### 4.6 `woffices-ui`

- `egui_kittest`: primera ejecución, importación simulada, búsqueda, apertura, cambio de tema, etiquetado.
- Snapshots de layout (biblioteca cómoda/compacta, lector, estados vacío/error).
- Atajos: cada fila de la tabla de atajos tiene una prueba de que dispara la acción.
- Accesibilidad: roles y etiquetas de los controles principales.
- Tokens: contraste AA calculado por prueba sobre ambos temas.

### 4.7 Extremo a extremo

```text
woffices --data-dir <tmp> --import <fixtures/> --no-window --exit-after-index
woffices --data-dir <tmp> --search "consulta" --json
woffices --data-dir <tmp> --diagnose --out <tmp>/diag.zip
```

Verifican arranque, indexado, búsqueda por CLI, exportación de diagnóstico y cierre limpio.

## 5. Fixtures

`woffices-testkit` genera PDFs deterministas con `printpdf` (dependencia de desarrollo) y versiona algunos binarios pequeños:

| Fixture | Propósito |
| :--- | :--- |
| `simple_3p.pdf` | Caso base, texto conocido |
| `unicode.pdf` | Acentos, CJK, emoji, RTL básico |
| `scanned.pdf` | Solo imagen, sin capa de texto |
| `encrypted.pdf` | Contraseña requerida |
| `corrupt.pdf` | Cabecera válida, contenido truncado |
| `zero_bytes.pdf` | Archivo vacío |
| `large_500p.pdf` | Rendimiento y paginación |
| `dup_a.pdf` / `dup_b.pdf` | Mismo contenido, distinto nombre |
| `weird name (ñ) [1].PDF` | Mayúsculas y Unicode en ruta |

Reglas:

- Nada de PDFs reales de usuarios en el repositorio.
- Los fixtures grandes se generan en el test, no se versionan.
- Cada fixture tiene un hash esperado para detectar cambios accidentales.

## 6. Fuzzing

| Target | Entrada | Objetivo |
| :--- | :--- | :--- |
| `fuzz_extract` | Bytes arbitrarios | Extracción de texto y metadatos sin pánico |
| `fuzz_render` | Bytes + tamaño | Rasterización acotada sin desbordamiento |
| `fuzz_query` | UTF-8 arbitrario | Parser de consultas sin pánico y con error posicional |
| `fuzz_normalize` | UTF-8 arbitrario | Normalización idempotente y límites válidos |
| `fuzz_snippet` | Texto + términos | Snippet con índices UTF-8 válidos |

- Corpus inicial: fixtures + PDFs públicos (p. ej., casos de PDF.js) con licencia compatible.
- Ejecución nocturna de 30 minutos por target en CI programado.
- Cualquier crash se reduce con `cargo fuzz tmin` y se añade al corpus y a las pruebas de regresión.
- Límite de memoria por ejecución (2 GB) y timeout de 10 s.

## 7. Benchmarks

| Benchmark | Herramienta | Umbral | Falla si |
| :--- | :--- | :--- | :--- |
| Hash 100 MB | `criterion` | ≥ 400 MB/s | < 300 MB/s |
| Insertar 10 000 docs | `criterion` | ≤ 2 s | > 3 s |
| Indexar 50 000 docs (texto sintético) | `criterion` | ≤ 6 min | > 8 min |
| Búsqueda p95 (50k docs) | `criterion` | ≤ 80 ms | > 120 ms |
| Búsqueda p95 (100k docs) | `criterion` | ≤ 150 ms | > 220 ms |
| Agrupar 1 000 aciertos | `criterion` | ≤ 5 ms | > 10 ms |
| Render A4 1200 px | `criterion` | ≤ 120 ms | > 180 ms |
| Snippet 100 KB | `criterion` | ≤ 1 ms | > 3 ms |

- Los benchmarks de PR corren en modo informativo; los de `main` publican una línea base y fallan el job si hay una regresión > 20 % en dos ejecuciones consecutivas.
- El corpus sintético se genera una vez y se cachea en CI.

## 8. CI

```yaml
# .github/workflows/ci.yml (esquema)
jobs:
  fmt:        cargo fmt --all --check
  clippy:     cargo clippy --workspace --all-targets -- -D warnings
  msrv:       cargo +1.80 check --workspace
  test:
    strategy: { matrix: { os: [windows-latest, ubuntu-latest, macos-latest] } }
    steps:
      - descargar y verificar PDFium (sha256) para el SO
      - cargo nextest run --workspace --all-features
      - cargo test --doc --workspace
  coverage:   cargo llvm-cov --workspace --fail-under-lines 70
  deny:       cargo deny check
  audit:      cargo audit
  ui:         cargo test -p woffices-ui --features kittest
  bench:      if: github.ref == 'refs/heads/main'  → criterion + baseline
  fuzz:       nightly cron  → 30 min por target
  package:    windows-latest  → MSI + ZIP (artefacto)
```

- **PDFium:** versión fijada (por ejemplo, `chromium/xxxx`) con checksum en `assets/pdfium.lock`; se descarga de un release estable de `pdfium-binaries`. Nunca se usa "latest".
- **Caché:** `~/.cargo`, `target`, PDFium y corpus de benchmarks.
- **Tiempo objetivo:** PR < 12 min; `main` < 25 min.
- **Ramas protegidas:** `fmt`, `clippy`, `test` y `deny` son obligatorios.

## 9. Política de `unsafe`

- Solo `woffices-pdf` puede contener `unsafe`; el resto lo prohíbe con `#![forbid(unsafe_code)]`.
- Cada bloque lleva `// SAFETY:` con la invariante que lo justifica.
- `unsafe_op_in_unsafe_fn = "deny"` y `undocumented_unsafe_blocks = "deny"` en Clippy.
- `cargo-geiger` se ejecuta en CI y publica el conteo; un aumento requiere justificación en el PR.
- Miri no puede atravesar FFI de PDFium; se usa en los módulos puros de `woffices-pdf` (filtros, raster) y en `core`.
- Revisión obligatoria de dos personas para cambios en la frontera FFI.

## 10. Lints y convenciones

```toml
# Cargo.toml del workspace
[workspace.lints.rust]
unsafe_op_in_unsafe_fn = "deny"
unused_must_use = "deny"
missing_debug_implementations = "warn"

[workspace.lints.clippy]
unwrap_used = "warn"
expect_used = "warn"
panic = "warn"
todo = "warn"
undocumented_unsafe_blocks = "deny"
```

- `rustfmt` por defecto, sin configuración personalizada salvo `edition = "2021"`.
- Nombres en inglés en el código; documentación de API en inglés; textos de usuario en español/inglés vía i18n.
- Errores con `thiserror`; contexto con `anyhow` solo en `apps/woffices` y `woffices-import`.
- Prohibido `println!`/`eprintln!` fuera de tests y del arranque temprano; se usa `tracing`.

## 11. Definición de terminado (por historia)

- [ ] Criterio de aceptación del requisito verificado manualmente y con prueba.
- [ ] Pruebas unitarias/integración añadidas y verdes en los tres SO.
- [ ] Sin `unwrap`/`panic` en rutas de producción.
- [ ] Cadenas externalizadas (es/en) y con texto revisado.
- [ ] Accesibilidad: foco, teclado y etiquetas del control nuevo.
- [ ] Presupuesto de rendimiento comprobado si toca una ruta caliente.
- [ ] Logs y errores con mensaje accionable.
- [ ] ADR actualizado si cambia una decisión estructural.
- [ ] Documentación de usuario actualizada si cambia un flujo.

## 12. Gestión de defectos

| Severidad | Ejemplo | SLA de corrección |
| :--- | :--- | :--- |
| S1 — Crítico | Pérdida de datos, crash al arrancar, corrupción de catálogo | 24 h, parche inmediato |
| S2 — Alto | Búsqueda no devuelve resultados, importación se detiene | 1 semana |
| S3 — Medio | UI incorrecta, atajo no funciona, error mal redactado | Próximo hito |
| S4 — Bajo | Cosmético, texto mejorable | Backlog |

- Todo S1/S2 requiere una prueba de regresión antes del arreglo.
- Los fallos de PDFium se etiquetan con la versión exacta del binario.

## 13. Métricas de calidad

| Métrica | Objetivo | Fuente |
| :--- | :--- | :--- |
| Sesiones sin fallo | ≥ 99.5 % | Contador local opt-in |
| Errores de importación | < 1 % de archivos | Logs agregados locales |
| Cobertura de crates críticos | Según §3.1 | CI |
| Regresiones de rendimiento | 0 en `main` | CI de benchmarks |
| Tiempo de CI en PR | < 12 min | GitHub Actions |
| Fallos de fuzzing abiertos | 0 | Cron de fuzzing |
