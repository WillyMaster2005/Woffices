<div align="center">

<img src="assets/logo-woffices.png" alt="Woffices Docs" width="96" />

# Woffices Docs

**Local-first PDF library, reader, and editor (WIP) for Windows 10/11 x64.**

References your PDFs in place — never copies or uploads them, with no account, cloud, required network, or telemetry.  
Native desktop UI built with **Rust + egui**, with live **English / Spanish** localization (follows your Windows language by default).

<p>
  <a href="README.md">Español</a> ·
  <strong>English</strong>
</p>

<p>
  <a href="https://github.com/WillyMaster2005/Woffices/releases/latest">
    <img src="https://img.shields.io/github/v/release/WillyMaster2005/Woffices?style=flat-square&label=release&color=2563eb" alt="Latest release" />
  </a>
  <a href="https://github.com/WillyMaster2005/Woffices/actions/workflows/ci.yml">
    <img src="https://img.shields.io/github/actions/workflow/status/WillyMaster2005/Woffices/ci.yml?style=flat-square&label=CI" alt="CI status" />
  </a>
  <a href="https://rustyard.store/apps/woffices-docs/">
    <img src="https://rustyard.store/badge.svg" alt="Listed on Rustyard" />
  </a>
  <img src="https://img.shields.io/badge/platform-Windows%2010%2F11%20x64-1e293b?style=flat-square" alt="Windows 10/11 x64" />
  <img src="https://img.shields.io/badge/Rust-2024%20%C2%B7%20MSRV%201.100-c2410c?style=flat-square" alt="Rust 2024 MSRV 1.100" />
  <a href="LICENSE">
    <img src="https://img.shields.io/badge/license-MIT-3b82f6?style=flat-square" alt="MIT license" />
  </a>
  <img src="https://img.shields.io/badge/privacy-offline%20%C2%B7%20no%20telemetry-15803d?style=flat-square" alt="Offline, no telemetry" />
</p>

<p>
  <a href="#download--quick-start"><strong>Download</strong></a> ·
  <a href="#features">Features</a> ·
  <a href="#verified-performance">Performance</a> ·
  <a href="#architecture">Architecture</a> ·
  <a href="CHANGELOG.md">Changelog</a>
</p>

</div>

---

> **Status (`0.18.0`):** Functional beta on **Windows 10/11 x64** with milestones **M1–M4 complete** and **M5 packaging** verified (portable ZIP, per-user MSI, SHA-256 checksums, `cargo-deny` license checks, boundary checks in CI, and benchmarks up to `100,000` documents).
>
> **WIP & signing notes:** Built-in **PDF editing** is still in development — use **Save a copy…** before replacing originals. Binaries are currently **unsigned** (Authenticode signing is pending for 1.0). Native Windows GDI printing was verified end-to-end against `Microsoft Print to PDF` and has not yet been tested on physical printers.

## Screenshots

| Library (*Obsidian* theme) | Reading Lists (manual order) |
| :---: | :---: |
| ![Woffices Docs Library](assets/screenshots/library.png) | ![Woffices Docs Reading List](assets/screenshots/reading-list.png) |

| Two-page Reader (*Soft dark* sheet theme) | Split view (two PDFs side by side) |
| :---: | :---: |
| ![Woffices Docs two-page dark reader](assets/screenshots/reader-dark.png) | ![Woffices Docs split view with two PDFs side by side](assets/screenshots/split-view.png) |

## Why Woffices Docs?

A fast, offline Rust alternative to **Adobe Acrobat, SumatraPDF, PDFgear, Foxit, and Calibre** for managing and reading local PDF collections.

| Principle | In practice |
| :--- | :--- |
| **Your files stay yours** | References PDFs in their original folders; uses **BLAKE3** hashes to track moved files and find duplicates without copying PDFs. |
| **Native speed, no Electron** | No WebView, no background daemon; PDFium runs isolated in a child process so a malformed PDF cannot crash the app. |
| **Private by design** | Zero accounts, zero cloud, zero telemetry, zero network sockets. Diagnostics and crash reports redact `<home>`. |
| **Checked in code** | Zero `.unwrap()` / `.expect()` / `panic!` in production (`deny` workspace lint), `unsafe` restricted solely to `woffices-pdf`, architectural boundaries enforced in CI. |

## Features

### Library & Search
- **Background indexing & reconciliation** with **BLAKE3** hashing, metadata/cover extraction via PDFium, and live folder watching (`notify`, ignores network paths).
- **Flexible organization:** real folder tree, combinable filters, **tags** with inline `+` creation and bulk actions, **Reading Lists** (manual order, progress bar, **Continue list**, **Open in tabs**, **Merge PDF**, and JSON backup), **BLAKE3 duplicate resolver** (with optional Recycle Bin confirmation), favorites, read/unread state, and saved searches.
- **Safe missing-file recovery:** **Relocate file…** (preserving tags and progress) and catalog-only removal without deleting files on disk.
- **Instant full-text search** powered by **Tantivy** (`texts.redb` compressed with **LZ4**) with highlighted snippets.
- **Optional local OCR:** recognizes scanned PDFs via native `Windows.Media.Ocr` or isolated external Tesseract, integrates word coordinates into reading/editing/`Ctrl + F`, and exports searchable PDF copies (`3 Tr`).
- **Quick Look (`Space`):** instant preview from the **Library** with `page + 1` preload, keyboard navigation, and a quick `Page N` jump pill.
- **Portable JSON backup** of metadata, tags, reading progress, personal bookmarks, and reading lists.
- **Native Windows notifications** for newly discovered PDFs (`AUMID` `Woffices.Docs` and `woffices-docs://` protocol in the MSI; PowerShell fallback in portable mode).

### Reader, Printing & Annotations
- **Fluid reading & tabs:** PDFium isolated in a child process (`--pdf-worker`), frameless browser-style window with unified tabs (**pinned tabs** and **study sessions**, `ADR-0025`, drag-to-reorder, `Ctrl + Shift + T` to reopen closed tabs, searchable tab list, and pinned **Woffices** quick menu), unified spring-physics scrolling (`ScrollSpring`), jump history (`Alt + ← / →`), personal bookmarks (`Ctrl + B`), two-page spread (`D`), and 4 sheet themes (*Original*, *Soft dark*, *Inverted dark*, *Sepia*) with optional image color preservation.
- **Book mode, Split view, Presentation & View rotation:** flip spreads in **Book mode (`B`, `ADR-0024`)** (standalone cover `C`, fit `F`), compare two PDFs or two pages side by side (**Split view `Ctrl + \`**, optional synchronized scroll), present fullscreen without HUD (**`F5`**, fit `F`), and temporarily rotate skewed scans in 90° steps (`Ctrl + Shift + R`) natively in PDFium without modifying the file.
- **Crisp rendering across zoom levels:** `SHARP_SCALE = 1.0` (`-75%` pixels/RAM/IPC vs `2.0x`), calibrated ClearType on light theme and even rotations, 1:1 pixel snapping, **512×512 viewport tiling at high zoom (`200%–400%`)** (`12 Mpx` LRU cache), exact zoom anchoring (vertical & horizontal), and `zoom_with_keyboard = false` so global UI never scales.
- **Deep links (`woffices-docs://`):** copy exact document + page links (including from notes/quotes) to jump straight back from external notes.
- **Sidebar (`I`):** **Outline**, **Pages** (thumbnails + drag-and-drop reordering), **Notes** (sticky notes, highlight, underline, strikeout, quoted snippets, Markdown/JSON export), and **Bookmarks**.
- **Native Windows GDI printing (`Ctrl + P`):** page ranges, orientation, scaling, copies, duplex, 300 DPI image fallback, and saved defaults.
- **Offline PDF utilities:** export current page as PNG, export full extracted text (Markdown/JSON), extract page ranges, merge PDFs, PDF from images (PNG/JPEG), text watermark, page numbers, and JPEG image compression.

### PDF Editor (WIP)
- Text boxes, PNG/JPEG images, highlight/underline/strikeout, sticky notes, page operations, reusable **signatures** (freehand drawing or PNG), and bounded redaction.
- Free rotation for text boxes/images/objects, **smart snap guides** (`Alt` disables), precision `X/Y/W/H/°` & Z-order inspector, marquee multi-selection, live single-page preview, 2-row compact ribbon/context bar, preserved inline styles, true justification, simple lists, format painter, `Ctrl + B / I / U`, **existing images (`TransformImage`)** (`cm`), and **7 embedded SIL OFL 1.1 editor fonts** (`Open Sans`, `Montserrat`, `Lora`, `Roboto`, `Poppins`, `Merriweather`, `JetBrains Mono`).
- Safety badge on pages containing risky constructs (`Type3`, inline images, or `Type0` without `/ToUnicode`) and confirmation before closing with unsaved edits.

### Accessibility, Themes & Compliance
- **Themes & Command palette:** 4 interface themes (*System*, *Obsidian*, *Warm night*, *Warm paper*) with 4 calibrated accent presets, unified flat sidebars, **Command palette (`Ctrl + K`)**, and keyboard shortcuts dialog (`F1`).
- Full keyboard navigation with visible focus rings, **AccessKit** labels, WCAG AA/AAA contrast tests, and built-in **Third-party licenses** viewer.
- Opt-in `.pdf` association on Windows without touching `UserChoice`.
- Redacted diagnostics via `woffices --diagnose --out report.txt`.

## Verified Performance

Measured in **release** using `bench.exe` on Windows x64 (`10k` run on `7b89f46`, `0.15.1`; pending re-measurement after `0.18.0` changes; `50k`/`100k` rows are from the previous measurement):

| Benchmark | Result | Target | Status |
| :--- | ---: | ---: | :---: |
| `blake3_hash (100 MB)` | **`1,703 MB/s`** | `>= 400 MB/s` | PASS |
| `snippet_100kb (p95)` | **`27.7 us`** | `<= 1.00 ms` | PASS |
| `catalog_filter_10k (p95)` | **`15.30 ms`** | `<= 30.00 ms` | PASS |
| `catalog_insert_batch (1000 -> 10k)` | **`139.13 ms`** | `<= 2.00 s` | PASS |
| `search_index (10k docs, 2 pp)` | **`40,256 docs/s`** | info | PASS |
| `search_query_p95 (10k docs)` | **`2.89 ms`** | `<= 80.00 ms` | PASS |
| `index_rebuild_texts (10k synthetic 2-page docs)` | **`487.36 ms`** | `<= 5 min` | PASS |
| `search_query_p95 (50,000 docs)` *(previous run)* | **`16.14 ms`** | `<= 80.00 ms` | PASS |
| `search_query_p95 (100,000 docs, 30,806 docs/s)` *(previous run)* | **`32.49 ms`** | `<= 80.00 ms` | PASS |

## Download & Quick Start

Download from [GitHub Releases](https://github.com/WillyMaster2005/Woffices/releases/latest) (all artifacts ship with `.sha256` checksums):

| Artifact | Recommended use |
| :--- | :--- |
| `WofficesDocs-0.18.0-x64.msi` | Per-user installer (no admin required), Start Menu shortcuts, native toast `AUMID`, and opt-in `.pdf` association. |
| `WofficesDocs-0.18.0-x64.zip` | **Portable** bundle (`woffices.exe` + `pdfium.dll` + all licenses). Recommended for portable/package-manager installs. |
| `woffices.exe` | Standalone executable with embedded PDFium (extracts to `%LOCALAPPDATA%\Woffices\Docs\runtime\` when `pdfium.dll` is not next to the binary). |

<details>
<summary><strong>Main shortcuts</strong></summary>

| Shortcut | Action |
| :--- | :--- |
| `Ctrl + K` | Command palette |
| `Ctrl + O` | Import folder |
| `Ctrl + ,` | Settings |
| `Ctrl + F` | Search library / inside document |
| `Ctrl + Shift + T` | Reopen closed tab |
| `F5` | Reconcile library / **Presentation mode** in reader |
| `F11` | Immersive fullscreen reading |
| `D` | Two-page spread |
| `F1` | Keyboard shortcuts dialog |
| `Enter` / `Space` *(Library)* | Open document / **Quick Look** |
| `Ctrl + 1` / `Ctrl + 2` *(Library)* | Grid / list view (`Ctrl + click` multi-select) |
| `→` / `←` *(Reader)* | Next / previous page |
| `Alt + ←` / `Alt + →` *(Reader)* | Jump history back / forward |
| `Ctrl + B` *(Reader)* | Toggle bookmark on current page |
| `Space` / `Shift + Space` *(Reader)* | Scroll |
| `I` *(Reader)* | Sidebar (*Outline / Pages / Notes / Bookmarks*) |
| `Ctrl + \` *(Reader)* | Split view |
| `Ctrl + Shift + R` *(Reader)* | Rotate view 90° (temporary) |
| `B` / `F` / `C` *(Reader)* | Book mode / fit page or width / standalone cover |
| `Ctrl + P` *(Reader)* | Print document |
| `Ctrl + +` / `Ctrl + -` / `Ctrl + 0` *(Reader)* | Zoom / reset to 100% |
| `Esc` | Close overlay/panel or return to library |

</details>

## Architecture

Strict hexagonal workspace (10 crates), enforced in CI via `scripts/check-boundaries.ps1`:

```mermaid
flowchart LR
    APP["apps/woffices<br/>composition · CLI · config"]
    UI["woffices-ui<br/>egui · theme · i18n · AccessKit"]
    CORE["woffices-core<br/>pure domain & errors"]
    PDF["woffices-pdf<br/>PDFium child process · GDI print (sole unsafe)"]
    EDIT["woffices-pdf-edit<br/>lopdf · pure Rust"]
    OCR["woffices-ocr<br/>Windows.Media.Ocr · isolated Tesseract"]
    STORE["woffices-store<br/>redb + LZ4"]
    SEARCH["woffices-search<br/>Tantivy full-text"]
    IMPORT["woffices-import<br/>BLAKE3 · notify · reconcile"]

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

## Build from Source

Requires Rust stable (`1.100+`, edition 2024) on Windows x64 and `pdfium.dll` in the workspace root (included in the repository):

```powershell
cargo fmt --all --check
.\scripts\check-boundaries.ps1
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace -- --test-threads=1
cargo run -p woffices
cargo run -p woffices-testkit --example bench --release -- --full
.\build-release.ps1
.\build-msi.ps1 -BuildRelease
.\build-zip.ps1
```

## Documentation

- [User Guide (ES)](docs/woffices-docs/guia-usuario.md) — onboarding, privacy, printing, and troubleshooting.
- [Vision](docs/woffices-docs/00-vision.md) · [Requirements](docs/woffices-docs/01-requisitos.md) · [Architecture](docs/woffices-docs/02-arquitectura.md) · [Detailed Design](docs/woffices-docs/03-diseno-detallado.md)
- [UI/UX](docs/woffices-docs/04-ui-ux.md) · [Data & Config](docs/woffices-docs/05-datos-y-configuracion.md) · [Quality](docs/woffices-docs/06-calidad.md) · [Distribution](docs/woffices-docs/07-distribucion.md)
- [Roadmap](docs/woffices-docs/09-roadmap.md) · [ADRs](docs/woffices-docs/adr/README.md) · [Repo rules](AGENTS.md)

## AI-Assisted Development

Parts of Woffices Docs (implementation, refactoring, tests, and documentation) are developed with the assistance of AI coding agents, guided by the repository rules and architectural boundaries in [AGENTS.md](AGENTS.md) and `.opencode/skills/rust-skills/`.

- All changes are directed and reviewed by the maintainer and verified with `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `scripts/check-boundaries.ps1`, and `cargo-deny` in CI.
- This disclosure applies **strictly to development**: the shipped application runs 100% offline/local-first and includes no AI features, external API calls, accounts, or telemetry.

## License

Licensed under the [MIT License](LICENSE). Third-party notices live in [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md) and [licenses/](licenses/); the **8 embedded SIL OFL 1.1 font licenses** live in `assets/fonts/*-OFL.txt` (copied into `licenses/fonts/` when packaging the ZIP).
