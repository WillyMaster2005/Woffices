<div align="center">

<img src="assets/logo-woffices.png" alt="Woffices Docs" width="96" />

# Woffices Docs

**Biblioteca, lector y editor (WIP) documental *local-first* para Windows 10/11 x64.**

Referencia tus PDFs en su ruta original: no los copia, no los sube y no requiere cuenta, nube, red ni telemetría.  
Interfaz nativa en **Rust + egui**, bilingüe **español / inglés** en vivo.

<p>
  <a href="https://github.com/WillyMaster2005/Woffices/releases/latest">
    <img src="https://img.shields.io/github/v/release/WillyMaster2005/Woffices?style=flat-square&label=release&color=2563eb" alt="Última release" />
  </a>
  <a href="https://github.com/WillyMaster2005/Woffices/actions/workflows/ci.yml">
    <img src="https://img.shields.io/github/actions/workflow/status/WillyMaster2005/Woffices/ci.yml?style=flat-square&label=CI" alt="Estado de CI" />
  </a>
  <a href="https://rustyard.store/apps/woffices-docs/">
    <img src="https://rustyard.store/badge.svg" alt="Listado en Rustyard" />
  </a>
  <img src="https://img.shields.io/badge/plataforma-Windows%2010%2F11%20x64-1e293b?style=flat-square" alt="Windows 10/11 x64" />
  <img src="https://img.shields.io/badge/Rust-2024%20%C2%B7%20MSRV%201.100-c2410c?style=flat-square" alt="Rust 2024 MSRV 1.100" />
  <a href="LICENSE">
    <img src="https://img.shields.io/badge/licencia-MIT-3b82f6?style=flat-square" alt="Licencia MIT" />
  </a>
  <img src="https://img.shields.io/badge/privacidad-sin%20red%20ni%20telemetr%C3%ADa-15803d?style=flat-square" alt="Sin red ni telemetría" />
</p>

<p>
  <strong>Español</strong> ·
  <a href="README.en.md">English</a>
</p>

<p>
  <a href="#descarga-e-inicio-rápido"><strong>Descargar</strong></a> ·
  <a href="#características">Características</a> ·
  <a href="#rendimiento-verificado">Rendimiento</a> ·
  <a href="#arquitectura">Arquitectura</a> ·
  <a href="docs/woffices-docs/guia-usuario.md">Guía de usuario</a> ·
  <a href="CHANGELOG.md">Changelog</a>
</p>

</div>

---

> **Estado (`0.18.0`):** Beta funcional con hitos **M1–M4 completados**, base de **M5** verificada (MSI, ZIP portable, `cargo-deny`, fronteras en CI, benchmarks hasta `100 000` documentos, impresión nativa GDI, diagnóstico redactado y `AccessKit`).
>
> **Aviso WIP y firma:** La **edición de PDF** sigue en desarrollo; usa **Guardar copia…** por defecto antes de sustituir un archivo original. Los binarios de release aún **no están firmados** (firma Authenticode pendiente para `1.0`). La **impresión nativa GDI** se validó de extremo a extremo contra `Microsoft Print to PDF` y sigue pendiente de prueba en impresora física.

## Capturas

| Biblioteca (*Obsidiana*) | Listas de lectura (orden manual) |
| :---: | :---: |
| ![Biblioteca de Woffices Docs](assets/screenshots/library.png) | ![Lista de lectura en Woffices Docs](assets/screenshots/reading-list.png) |

| Lector a doble página (*Oscuro suave*) | Vista dividida (dos PDFs lado a lado) |
| :---: | :---: |
| ![Lector de Woffices Docs en doble página oscura](assets/screenshots/reader-dark.png) | ![Vista dividida en Woffices Docs con dos PDFs lado a lado](assets/screenshots/split-view.png) |

## ¿Por qué Woffices Docs?

| Principio | Qué significa en la práctica |
| :--- | :--- |
| **Tus archivos siguen siendo tuyos** | Referencia los PDFs donde ya están; el catálogo usa hashes **BLAKE3** para detectar movimientos y duplicados sin copiar archivos. |
| **Velocidad nativa, cero Electron** | Sin WebView ni servicios en segundo plano; PDFium aislado en proceso hijo (`pdfium.dll` junto al exe, o embebido opt-in). |
| **Privacidad por diseño** | Sin cuenta, sin nube, sin telemetría y sin sockets de red. Diagnósticos y reportes de fallo redactan `<home>`. |
| **Fiabilidad comprobada en código** | `0` `.unwrap()` / `.expect()` / `panic!` en producción (`deny` en el workspace), `unsafe` confinado exclusivamente a `woffices-pdf` y fronteras verificadas en CI. |

## Características

### Biblioteca y búsqueda
- **Importación y reconciliación en segundo plano** con hash **BLAKE3**, lectura de metadatos/portadas vía PDFium y vigilancia en tiempo real (`notify`, solo con la app abierta; ignora rutas de red).
- **Organización flexible:** árbol de carpetas importadas, filtros combinables, etiquetas con `+` y acciones masivas, **Listas de lectura ordenadas** (progreso, **Continuar lista**, **Abrir en pestañas** y **Unir en PDF**), resolución guiada de duplicados `BLAKE3`, favoritos, estado leído/no leído y búsquedas guardadas.
- **Recuperación segura de faltantes:** **Reubicar archivo…** (conservando etiquetas y progreso), borrado individual y **Quitar faltantes (N)** sin tocar archivos en disco.
- **Búsqueda full-text instantánea** con **Tantivy** (`texts.redb` comprimido con **LZ4**) y fragmentos resaltados en el resultado.
- **OCR local opcional:** reconoce PDFs escaneados con `Windows.Media.Ocr` nativo o Tesseract externo aislado, integra coordenadas de palabras en lectura/edición/`Ctrl + F` y exporta copias PDF buscables (`3 Tr`).
- **Vista rápida (*Quick Look* con `Espacio`):** previsualiza cualquier PDF desde **Biblioteca** al instante con precarga de `página + 1`, navegación por teclado y salto directo `Pág. N`.
- **Respaldo portable JSON** de metadatos, etiquetas, progreso de lectura, marcadores personales y listas de lectura.
- **Notificaciones nativas de Windows** para PDFs nuevos (`AUMID` `Woffices.Docs` y protocolo `woffices-docs://` en el MSI; respaldo PowerShell en modo portable).

### Lector, impresión y anotaciones
- **Lectura fluida y pestañas:** PDFium aislado en proceso hijo (`--pdf-worker`), barra de título sin marco con pestañas estilo navegador (**pestañas fijadas** y **sesiones de estudio**, `ADR-0025`, reordenar por arrastre, `Ctrl + Shift + T` para reabrir pestañas cerradas, selector con filtro y menú contextual en **Woffices**), scroll unificado (`ScrollSpring`), historial de saltos (`Alt + ← / →`), marcadores personales (`Ctrl + B`), doble página (`D`) y 4 temas de hoja (*Original*, *Oscuro suave*, *Oscuro invertido* y *Sepia*) con preservación opcional de color en imágenes.
- **Modo libro, vista dividida, presentación y rotación:** hojea pliegos con **modo libro (`B`, `ADR-0024`)** (portada suelta `C`, ajuste `F`), compara dos PDFs o dos páginas lado a lado (**vista dividida `Ctrl + \`**, scroll sincronizado opcional), presenta a pantalla completa sin HUD (**`F5`**, ajuste `F`) y rota escaneos temporalmente en pasos de 90° (`Ctrl + Shift + R`) con rotación nativa en PDFium sin modificar el archivo.
- **Render nítido en todo zoom:** `SHARP_SCALE = 1.0` (`-75 %` píxeles/RAM/IPC frente a `2.0x`), ClearType calibrado en tema claro y rotaciones pares, *pixel snapping* 1:1, **render por *tiles* `512×512` en zoom alto (`200%–400%`)** con caché LRU de `12 Mpx`, ancla exacta de zoom (vertical y horizontal) y `zoom_with_keyboard = false` para no escalar la UI global.
- **Enlaces profundos `woffices-docs://`:** copia un enlace exacto a documento y página (o desde notas/citas) para abrirlo directamente desde notas externas.
- **Panel lateral (`I`)** con **Índ./Capítulos**, **Páginas** (miniaturas, acciones y reordenamiento con arrastrar y soltar), **Notas** (notas adhesivas `/Text`, resaltado, subrayado y tachado con citas, filtros y exportación MD/JSON) y **Marc.** (marcadores personales).
- **Impresión nativa Windows GDI (`Ctrl + P` / `Imprimir…`, ADR-0020):** rango de páginas, orientación, escala, copias, doble cara, modo imagen 300 DPI, propiedades del controlador y ajustes persistidos en `config.toml`.
- **Herramientas de página y utilidades offline:** exportar página actual o texto completo (MD/JSON), extraer rango de páginas, unir varios PDFs, PDF desde imágenes, marca de agua, numeración de páginas y compresión JPEG.

### Edición de PDF (WIP)
- Cuadros de texto, imágenes PNG/JPEG, resaltado, notas adhesivas, operaciones de página y redacción acotada (incl. fuentes `Type0/CID` horizontales con `DescendantFonts`).
- Vista previa en vivo de 1 página, **7 familias tipográficas SIL OFL 1.1 embebidas** (`Open Sans`, `Montserrat`, `Lora`, `Roboto`, `Poppins`, `Merriweather`, `JetBrains Mono`), ribbon y menú contextual compactos de 2 filas, estilos inline preservados, justificado real, listas simples, brocha de formato y atajos `Ctrl + B / I / U`.
- **Firmas y composición avanzada:** firmas reutilizables (dibujo a mano alzada o PNG), rotación libre de cuadros/imágenes/objetos, **guías magnéticas inteligentes** (`Alt` las desactiva), inspector de precisión `X/Y/W/H/°` y orden Z, y multiselección por marquesina.
- **Imágenes existentes (`TransformImage`):** mover, redimensionar, rotar 90°, voltear H/V y reemplazar en el sitio (`cm`) sin dañar texto solapado.
- **Avisos de seguridad:** pastilla discreta en la cinta cuando una página o sus `Form XObjects` anidados usan fuentes `Type3`, imágenes inline (`BI`/`ID`/`EI`) o `Type0` sin `/ToUnicode`, además de confirmación al cerrar con cambios pendientes y bordes discontinuos adaptados al tema de hoja.

### Accesibilidad, temas y cumplimiento
- **Temas y paleta de comandos:** 4 temas de interfaz (*Sistema*, *Obsidiana*, *Noche cálida* y *Papel claro*) con 4 presets de acento calibrados, paneles laterales planos unificados, **paleta de comandos (`Ctrl + K`)** y diálogo de atajos (`F1`).
- Navegación por teclado con foco visible, etiquetas **AccessKit** y contraste WCAG AA/AAA verificado por pruebas.
- Asociación opt-in de `.pdf` en Windows sin modificar `UserChoice` (ADR-0018).
- **Diagnóstico redactado** (`woffices --diagnose --out informe.txt`), reportes locales de fallo en `<data_dir>/crashes/` (máx. 10) y visor integrado **Ajustes → Acerca de → Ver licencias de terceros**.

## Rendimiento verificado

Mediciones obtenidas en **release** con `bench.exe` frente a los presupuestos de [06-calidad.md](docs/woffices-docs/06-calidad.md) (medición `10k` ejecutada sobre `7b89f46`, `0.15.1`; pendiente re-medición tras cambios de `0.18.0`; `50k`/`100k` corresponden a la medición histórica previa):

| Benchmark | Resultado | Objetivo | Estado |
| :--- | ---: | ---: | :---: |
| `blake3_hash (100 MB)` | **`1 703 MB/s`** | `≥ 400 MB/s` | PASS |
| `snippet_100kb (p95)` | **`27.7 µs`** | `≤ 1.00 ms` | PASS |
| `catalog_filter_10k (p95)` | **`15.30 ms`** | `≤ 30.00 ms` | PASS |
| `catalog_insert_batch (1000→10k)` | **`139.13 ms`** | `≤ 2.00 s` | PASS |
| `search_index (10k docs, 2 pp)` | **`40 256 docs/s`** | info | PASS |
| `search_query_p95 (10k docs)` | **`2.89 ms`** | `≤ 80.00 ms` | PASS |
| `index_rebuild_texts (10k, docs sintéticos 2 pp)` | **`487.36 ms`** | `≤ 5 min` | PASS |
| `search_query_p95 (50 000 docs)` *(medición previa)* | **`16.14 ms`** | `≤ 80.00 ms` | PASS |
| `search_query_p95 (100 000 docs, 30 806 docs/s)` *(medición previa)* | **`32.49 ms`** | `≤ 80.00 ms` | PASS |

## Descarga e inicio rápido

Descarga el artefacto que prefieras desde [GitHub Releases](https://github.com/WillyMaster2005/Woffices/releases/latest) (cada release incluye checksums `.sha256`):

| Artefacto | Uso recomendado |
| :--- | :--- |
| `WofficesDocs-0.18.0-x64.msi` | Instalación por usuario (sin administrador), accesos directos, notificaciones con `AUMID` y «Abrir con» opt-in. |
| `WofficesDocs-0.18.0-x64.zip` | Ejecución portable con `woffices.exe` + todas las licencias (`licenses/` y `licenses/fonts/`). |
| `woffices.exe` | Ejecutable único con PDFium embebido (se extrae a `%LOCALAPPDATA%\Woffices\Docs\runtime\` si no hay `pdfium.dll` junto al binario). |

1. **Importar:** añade carpetas desde el recorrido inicial, **Ajustes → Biblioteca** o arrastrando carpetas/PDFs a la ventana.
2. **Buscar y abrir:** escribe en la barra superior o pulsa `Ctrl + K` para abrir la paleta de comandos.
3. **Editar con seguridad:** activa **Editar** en el lector, revisa la vista previa y guarda con **Guardar copia…** mientras la edición siga en WIP.
4. **Diagnóstico:** ejecuta `woffices --diagnose --out informe.txt` para generar un informe redactado sin rutas ni títulos.

<details>
<summary><strong>Atajos principales</strong></summary>

| Atajo | Acción |
| :--- | :--- |
| `Ctrl + K` | Paleta de comandos |
| `Ctrl + O` | Importar carpeta |
| `Ctrl + ,` | Ajustes |
| `Ctrl + F` | Buscar en la biblioteca / documento |
| `Ctrl + Shift + T` | Reabrir pestaña cerrada |
| `F5` | Reconciliar biblioteca / **Modo presentación** en el lector |
| `F11` | Modo lectura inmersivo |
| `D` | Vista a doble página |
| `F1` | Diálogo de atajos |
| `Enter` / `Espacio` *(Biblioteca)* | Abrir documento / **Vista rápida (Quick Look)** |
| `Ctrl + 1` / `Ctrl + 2` *(Biblioteca)* | Cuadrícula / lista (`Ctrl + clic` selección múltiple) |
| `→` / `←` *(Lector)* | Página siguiente / anterior |
| `Alt + ←` / `Alt + →` *(Lector)* | Historial de saltos |
| `Ctrl + B` *(Lector)* | Añadir / quitar marcador |
| `Espacio` / `Mayús + Espacio` *(Lector)* | Desplazar |
| `I` *(Lector)* | Panel lateral (**Índ./Capítulos / Páginas / Notas / Marc.**) |
| `Ctrl + \` *(Lector)* | Vista dividida |
| `Ctrl + Shift + R` *(Lector)* | Rotar vista 90° (temporal) |
| `B` / `F` / `C` *(Lector)* | Modo libro (hojear) / ajustar página o ancho / portada suelta |
| `Ctrl + P` *(Lector)* | Imprimir documento |
| `Ctrl + +` / `Ctrl + -` / `Ctrl + 0` *(Lector)* | Zoom / restablecer al 100 % |
| `Esc` | Cerrar capa o volver |

</details>

## Arquitectura

Arquitectura hexagonal estricta en un workspace de 10 crates, verificada automáticamente en CI con `scripts/check-boundaries.ps1`:

```mermaid
flowchart LR
    APP["apps/woffices<br/>composición · CLI · config"]
    UI["woffices-ui<br/>egui · tema · i18n · AccessKit"]
    CORE["woffices-core<br/>dominio puro y errores"]
    PDF["woffices-pdf<br/>PDFium · impresión GDI (único unsafe)"]
    EDIT["woffices-pdf-edit<br/>lopdf · Rust puro"]
    OCR["woffices-ocr<br/>Windows.Media.Ocr · Tesseract aislado"]
    STORE["woffices-store<br/>redb + LZ4"]
    SEARCH["woffices-search<br/>Tantivy full-text"]
    IMPORT["woffices-import<br/>BLAKE3 · notify · reconciliación"]

    APP --> UI
    APP --> PDF
    APP --> EDIT
    APP --> OCR
    APP --> STORE
    APP --> SEARCH
    APP --> IMPORT
    UI --> CORE
    PDF --> CORE
    EDIT --> CORE
    OCR --> CORE
    STORE --> CORE
    SEARCH --> CORE
    IMPORT --> CORE
```

<details>
<summary><strong>Estructura del workspace y compilación local</strong></summary>

```text
Cargo.toml                 # [workspace] (fuente única de versión y lints)
crates/
  woffices-core/           # dominio puro: tipos y errores (sin egui/redb/PDFium)
  woffices-pdf/            # PDFium: render, filtros, worker e impresión GDI
  woffices-pdf-edit/       # edición, anotaciones, páginas y detección de riesgos
  woffices-ocr/            # OCR local opcional (Windows.Media.Ocr / Tesseract)
  woffices-ui/             # tema, i18n, AccessKit y componentes egui
  woffices-store/          # catálogo y textos locales con redb + LZ4
  woffices-search/         # índice full-text por página con Tantivy
  woffices-import/         # recorrido, hash BLAKE3, watcher y reconciliación
  woffices-testkit/        # fixtures deterministas, integración y benchmarks
apps/
  woffices/                # binario: composición, CLI, config, crash y plataforma
installer/                 # instalador MSI (WiX v5) por usuario
scripts/                   # check-boundaries.ps1 y generate-third-party-licenses.ps1
docs/woffices-docs/        # visión, arquitectura, guía, calidad, roadmap y ADRs
```

**Requisitos:** Rust estable (MSRV `1.100`, edición `2024`), `pdfium.dll` x64 en la raíz del workspace (incluida en el repositorio), Windows 10/11 x64 y opcionalmente WiX `5.x` (`dotnet tool install --global wix`) para empaquetar el MSI.

```powershell
cargo run -p woffices -- sample.pdf
cargo run -p woffices -- --diagnose --out informe.txt
.\scripts\check-boundaries.ps1
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace -- --test-threads=1
cargo run -p woffices-testkit --example bench --release -- --full
.\build-release.ps1
.\build-msi.ps1 -BuildRelease
.\build-zip.ps1
```

Los artefactos se generan en `dist\woffices.exe`, `dist\WofficesDocs-<version>-x64.msi` y `dist\WofficesDocs-<version>-x64.zip`.

</details>

## Documentación

- [Guía de usuario](docs/woffices-docs/guia-usuario.md) — primeros pasos, privacidad, impresión y solución de problemas.
- [Visión](docs/woffices-docs/00-vision.md) · [Requisitos](docs/woffices-docs/01-requisitos.md) · [Arquitectura](docs/woffices-docs/02-arquitectura.md) · [Diseño detallado](docs/woffices-docs/03-diseno-detallado.md)
- [UI/UX](docs/woffices-docs/04-ui-ux.md) · [Datos y configuración](docs/woffices-docs/05-datos-y-configuracion.md) · [Calidad](docs/woffices-docs/06-calidad.md) · [Distribución](docs/woffices-docs/07-distribucion.md)
- [Roadmap](docs/woffices-docs/09-roadmap.md) · [ADRs](docs/woffices-docs/adr/README.md) · [Reglas del repo](AGENTS.md)

## Uso de IA en el desarrollo

Parte del código, la refactorización, las pruebas y la documentación de Woffices Docs se desarrollan con asistencia de agentes de programación con IA, siguiendo las convenciones y restricciones definidas en [AGENTS.md](AGENTS.md) y en `.opencode/skills/rust-skills/`.

- Todo cambio se dirige y revisa bajo responsabilidad del mantenedor y se valida con `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `scripts/check-boundaries.ps1` y `cargo-deny` en CI.
- Esta declaración aplica **únicamente al proceso de desarrollo**: la aplicación en ejecución es 100 % local-first y no integra modelos de IA, llamadas a APIs externas ni telemetría.

## Licencia

El código propio de Woffices Docs se distribuye bajo la licencia **MIT** ([LICENSE](LICENSE)). Los componentes de terceros y las fuentes tipográficas embebidas conservan sus respectivas licencias (PDFium BSD-3-Clause y librerías nativas en [licenses/](licenses/), **8 familias SIL OFL 1.1** en `assets/fonts/*-OFL.txt` —copiadas a `licenses/fonts/` al empaquetar el ZIP— y crates de Rust); consulta [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md) o **Ajustes → Acerca de → Ver licencias de terceros** dentro de la aplicación.

<div align="center"><sub>Hecho con Rust, egui y PDFium · Local-first, sin nube ni telemetría.</sub></div>
