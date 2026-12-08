# Visor de Archivos PDF en Rust (Impeccable Dark Edition) 🌙📄

Visor PDF nativo para Windows construido con **Rust**, **egui/eframe**, **Google PDFium** y la filosofía de diseño **Impeccable**.

---

## Características Principales

### 1. Lectura continua
- Las páginas se colocan **en fila**, una detrás de otra, dentro de un área de desplazamiento continuo: al hacer scroll aparece la página siguiente sin cambiar de vista.
- Solo se renderizan las hojas visibles (más una de margen); las lejanas se liberan para mantener el consumo de memoria acotado.
- El render se ejecuta en un **hilo de trabajo** con `pdfium-render` en modo `sync`, por lo que la interfaz sigue respondiendo mientras se rasteriza.
- **Render progresivo**: primero aparece una pasada rápida (escala 1.0) y, al dejar de interactuar ~160 ms, se sustituye por una pasada nítida (escala 1.5). Las peticiones obsoletas se cancelan al cambiar de zoom, tema o página.
- Presupuesto de píxeles por pasada (2 M en rápida, 3,5 M en nítida) y tope de 8192 px por textura: los zooms altos no disparan rasterizados de varios megapíxeles.
- El documento se mantiene abierto en memoria: ni el zoom ni el cambio de tema vuelven a abrir el archivo desde disco.
- Arrastre con el ratón (`drag-to-scroll`) y rueda para desplazarse.

### 2. Modo Oscuro Integral (Dual Dark Mode)
- **UI Dark Mode**: grises carbón y grafito (`#0d0e12`, `#16181e`, `#1c1f27`) calibrados para evitar deslumbramiento.
- **Filtros de hoja**:
  - 🌙 **Oscuro Suave**: remapea blancos a carbón (`#1e2025`) y negros a blanco hueso (`#dbe0e8`).
  - 🔄 **Oscuro Invertido**: inversión fotográfica completa.
  - 📜 **Sepia Cálido**: tono de papel añejo con menos luz azul.
  - ☀️ **Claro (Original)**: colores originales del autor.

### 3. Navegación ergonómica
- Controles de primera / anterior / siguiente / última página, salto numérico directo e índice lateral virtualizado.
- El indicador de página sigue automáticamente a la hoja que encabeza el viewport.
- Zoom con anclaje: la parte del documento que estás leyendo se mantiene en su sitio al ampliar o reducir.
- Atajos:
  - `Ctrl + O`: abrir PDF.
  - `Ctrl + +` / `Ctrl + -`: zoom; `Ctrl + rueda`: zoom continuo; `Ctrl + 0`: 100%.
  - `← / →`, `RePág / AvPág`, `Home / End`: navegación.

### 4. Carga rápida de archivos
- **Drag & Drop** de archivos `.pdf` (también `.PDF`).
- Selector nativo (`rfd`) y argumento por línea de comandos: `cargo run -- mi_documento.pdf`.
- La DLL de PDFium se busca junto al ejecutable y, si no está, se extrae desde el propio binario a `%TEMP%` con un nombre único por versión.

---

## Requisitos y configuración

- Rust 1.80+ (`rustup`).
- `pdfium.dll` de 64 bit incluido o accesible por el sistema.

## Ejecución

```bash
cargo run -- sample.pdf
```

Compilación para distribución:

```powershell
.\build-release.ps1
```

El ejecutable se genera en `dist\pdf_viewer_rust.exe` (perfil release con LTO y símbolos eliminados). El script usa un sustituto de `dlltool` y `rust-lld` incluidos en el proyecto porque esta toolchain `windows-gnu` no tiene un ensamblador `as` funcional; así la compilación es reproducible sin instalar MinGW.

## Tests

```bash
cargo test
```

Incluyen filtros de color, apertura/render de `sample.pdf` y un PDF multipágina generado en tiempo de test.
