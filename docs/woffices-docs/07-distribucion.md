# 07 — Distribución

## 1. Plataformas objetivo

| Plataforma | Arquitectura | Estado | Notas |
| :--- | :--- | :--- | :--- |
| Windows 10 1809+ | x64 | **MVP** | Objetivo principal |
| Windows 11 | x64 | **MVP** | Igual que Windows 10 |
| Windows 11 | ARM64 | Posterior | PDFium ARM64 y build cruzado |
| macOS 13+ | arm64/x64 | Posterior | PDFium por plataforma; `.app` + notarización |
| Linux (Ubuntu/Fedora) | x64 | Posterior | AppImage/Flatpak; PDFium del sistema o empaquetado |

El MVP se distribuye **solo para Windows 10/11 x64**. No hay edición de pago, licencia por usuario, activación ni cuenta: el instalador completo es gratuito. El MVP no se distribuye en Store. El diseño evita dependencias de Windows en `core`, `store`, `search` e `import` para no bloquear el port.

## 2. Artefactos

| Artefacto | Contenido | Uso |
| :--- | :--- | :--- |
| `WofficesDocs-<ver>-x64.msi` | Binario, PDFium, accesos directos, licencias | Instalación normal |
| `WofficesDocs-<ver>-x64.zip` | Ejecutable portable (`woffices.exe`) con `LICENSE`, `THIRD_PARTY_LICENSES.md`, `licenses/` y `licenses/fonts/` | Sin instalación, USB |
| `WofficesDocs-<ver>-x64.msi.sha256` | Checksum | Verificación |
| `winget` manifest | Referencia al MSI | Canal secundario (post-MVP) |

- **PDFium** viaja junto al ejecutable (`pdfium.dll`, ~7,8 MB). En modo un solo archivo (feature `embedded-pdfium`) se comprime dentro del `.exe` y se extrae a `%LOCALAPPDATA%\Woffices\Docs\runtime\pdfium-<versión>\` con escritura atómica y verificación de checksum; nunca se sobrescribe una DLL en uso.
- **Tamaño objetivo:** MSI ≤ 30 MB, ZIP ≤ 28 MB, exe con PDFium embebido ≤ 35 MB.
- **Recursos:** iconos Phosphor (MIT/Apache-2.0) mediante `egui-phosphor`; la fuente de iconos va dentro del binario. Además se embeben **8 familias tipográficas libres bajo SIL OFL 1.1** (`Inter` solo para UI, más `JetBrains Mono`, `Lora`, `Merriweather`, `Montserrat`, `Open Sans`, `Poppins` y `Roboto`) cuyos archivos `*-OFL.txt` viven en `assets/fonts/` y se copian a `licenses/fonts/` al empaquetar.

## 3. Instalación

- **Por usuario**, sin privilegios de administrador: `%LOCALAPPDATA%\Programs\Woffices Docs\`.
- Datos en `%LOCALAPPDATA%\Woffices\Docs\` y configuración en `%APPDATA%\Woffices\Docs\`.
- Acceso directo en el menú Inicio; escritorio opcional (casilla).
- Asociación de archivos `.pdf` **opt-in** en el instalador y en Ajustes; nunca se roba la asociación por defecto. En el ejecutable portable se activa desde **Ajustes > Archivos** o con `woffices --register-pdf` (ProgID `WofficesDocs.pdf` en `HKCU`, sin tocar `UserChoice`; ver [ADR-0018](adr/0018-asociacion-pdf-opt-in.md)).
- Desinstalación: elimina el programa; pregunta si conservar datos (por defecto **conservar**).
- Actualización in-place: cierra la app, reemplaza binarios y conserva datos y configuración.

## 4. Firma y confianza

- **Authenticode** con certificado EV en el MSI y el `.exe`; *timestamp* RFC 3161.
- Publicación de `SHA256` junto a cada artefacto y en la página de descarga.
- Reputación de SmartScreen: se mantiene una URL de descarga estable y se evita cambiar el nombre del binario; el certificado EV reduce la fricción inicial.
- Verificación en la app: la actualización descarga un manifiesto firmado y comprueba la firma **antes** de ofrecer la descarga.
- Build reproducible en la medida de lo posible: versión de Rust fijada (`rust-toolchain.toml`), lockfile, PDFium con checksum y `--remap-path-prefix` para no filtrar rutas.

## 5. Actualizaciones

| Aspecto | Decisión |
| :--- | :--- |
| Comprobación | Opt-in, manual o cada 7 días si el usuario lo activa |
| Transporte | HTTPS a un endpoint estático |
| Manifiesto | JSON firmado con **minisign**; incluye versión, URL, SHA256 y notas |
| Descarga | Solo con consentimiento; se verifica hash y firma |
| Instalación | Se lanza el MSI y se cierra la app; el usuario ve el progreso |
| Rollback | Se conserva el instalador anterior; los datos migran solo hacia adelante |
| Sin conexión | La app funciona igual; el aviso es discreto y descartable |

No hay actualización silenciosa en 1.0. La descarga en segundo plano sin instalar se evalúa después.

## 6. Diagnóstico y fallos

- **Crash handler** local (`std::panic::set_hook` en `apps/woffices/src/crash.rs`): guarda informes redactados `crash-*.log` en `crashes/` (máximo 10), con versión, SO y backtrace/payload truncado. No se envía nada automáticamente.
- En el siguiente arranque: "La aplicación se cerró inesperadamente" con opciones **Ver detalles**, **Abrir carpeta** y **Copiar diagnóstico**. No se envía nada automáticamente ni existe telemetría.
- `woffices --diagnose --out <ruta.txt>` genera un informe `.txt` de texto plano (escritura atómica) con:
  - versión de app, Rust, PDFium y esquema de datos;
  - configuración redactada (`<home>`, raíces enmascaradas);
  - métricas locales (conteos, tamaños de catálogo/textos/índice e informes en `crashes/`);
  - sin documentos, sin texto y sin rutas completas.
- Consulta la [guía de usuario](guia-usuario.md) para pasos de diagnóstico y solución de problemas.
- El informe se puede adjuntar manualmente a un issue; no hay subida automática.

## 7. Licencias y cumplimiento

| Componente | Licencia | Obligación |
| :--- | :--- | :--- |
| Código propio | MIT | Incluir `LICENSE` |
| PDFium y `pdfium-binaries` | BSD-3-Clause / MIT | Avisos en `licenses/` (incl. `pdfium.txt`, `pdfium-binaries.txt` y librerías nativas) |
| Fuentes embebidas (8 familias) | SIL OFL 1.1 | Incluir `assets/fonts/*-OFL.txt` (`licenses/fonts/` en el MSI/ZIP); respetar *Reserved Font Names* |
| Tantivy, lopdf, lz4_flex, rfd | MIT | Aviso en `THIRD_PARTY_LICENSES.md` |
| egui/eframe, egui-phosphor, redb, pdfium-render | MIT OR Apache-2.0 | Aviso en `THIRD_PARTY_LICENSES.md` |
| notify, blake3 | CC0-1.0 (o Apache-2.0) | Aviso en `THIRD_PARTY_LICENSES.md` |
| `THIRD_PARTY_LICENSES.md` | — | Inventario completo (nativos, fuentes OFL y crates Rust para Windows x64) |

- El MSI instala `LICENSE`, `THIRD_PARTY_LICENSES.md`, `licenses/` y `licenses/fonts/`; además la app embebe `LICENSE` y `THIRD_PARTY_LICENSES.md` en **Ajustes → Acerca de → Ver licencias de terceros** (disponible también en modo portable).
- `deny.toml` fija la allowlist de licencias permisivas y se ejecuta automáticamente en [ci.yml](../../.github/workflows/ci.yml) (`cargo-deny-action`, `check licenses`).
- PDFium se distribuye embebido en `woffices.exe`; se incluyen su `licenses/pdfium.txt`, `licenses/pdfium-binaries.txt` y los textos de las 17 librerías nativas asociadas.
- `THIRD_PARTY_LICENSES.md` se regenera con `.\scripts\generate-third-party-licenses.ps1` (desde `cargo metadata --format-version 1 --filter-platform x86_64-pc-windows-gnu`, `licenses/` y `assets/fonts/*-OFL.txt`).
- Revisión legal antes de 1.0 si se añade OCR (Tesseract, Apache-2.0) o cualquier dependencia copyleft (GPL/LGPL/MPL sin alternativa permisiva).

## 8. Primera ejecución y onboarding

1. Splash < 1 s; si es la primera vez, onboarding de 3 pasos.
2. **Paso 1:** qué hace y qué no (local-first, no sube archivos).
3. **Paso 2:** elegir carpetas; mostrar cuántos PDFs se han encontrado.
4. **Paso 3:** preferencias rápidas (tema, idioma, asociación de archivos opcional).
5. Indexación en segundo plano con progreso visible; la biblioteca ya es usable.

Sin registro, sin cuenta, sin correo. El onboarding se puede repetir desde Ayuda.

## 9. Matriz de soporte

| Elemento | Soportado |
| :--- | :--- |
| Windows 10 1809+ / 11 x64 | Sí (MVP) |
| Windows Server | No probado; sin soporte |
| Rutas UNC | Sí (reconciliación manual) |
| Unidades extraíbles | Sí |
| OneDrive / Dropbox | Sí, con advertencia y exclusión de archivos en la nube no disponibles |
| Antivirus agresivo | Puede bloquear la DLL; se documenta y se añade exclusión manual |
| Perfiles móviles / roaming | Datos en Local; configuración en Roaming |
| Varios monitores y DPI mixto | Sí |
| Lector de pantalla | AccessKit (objetivo AA) |

## 10. Versionado

- **SemVer** para la app; `0.x` hasta 1.0 (los cambios de datos pueden requerir migración).
- **Esquema de datos** independiente (`catalog schema 5` en `catalog.redb`, `texts.redb`, `index/`).
- Una app más nueva migra datos hacia adelante; una app más vieja se niega a abrir datos más nuevos con mensaje claro.
- `CHANGELOG.md` por release con secciones Añadido/Cambiado/Corregido/Seguridad.
- Cada release incluye notas de migración si afecta a datos.

## 11. Checklist de release

- [ ] `cargo test --workspace` y `cargo nextest` verdes en Windows/macOS/Linux.
- [ ] `cargo clippy -D warnings`, `fmt`, `deny`, `audit` verdes.
- [ ] Benchmarks sin regresión > 20 %.
- [ ] PDFium fijado y checksum verificado.
- [ ] Versión en `Cargo.toml` (única fuente de verdad de la app; `VERSION` en raíz corresponde a PDFium `160.0.8165.0`), `Cargo.lock` y `CHANGELOG.md`.
- [ ] `THIRD_PARTY_LICENSES.md` regenerado si cambiaron dependencias.
- [ ] MSI y ZIP firmados (cuando se active Authenticode) y checksums `.sha256` publicados.
- [ ] Instalación limpia, actualización desde la versión anterior y desinstalación probadas en una VM Windows limpia.
- [ ] Onboarding y asociación de archivos probados.
- [ ] `--diagnose` genera un informe `.txt` redactado sin datos sensibles.
- [ ] Notas de release y changelog publicados.
- [ ] Copia del instalador y símbolos (PDB) archivados.

## 12. Canales y soporte

| Canal | Estado |
| :--- | :--- |
| Descarga directa (web estática) | MVP |
| GitHub Releases | MVP (artefactos + checksums) |
| WinGet | Post-MVP |
| Microsoft Store (MSIX) | Evaluar tras 1.0 |
| Soporte | Issues de GitHub + `--diagnose`; sin SLA en 1.0 |

## 13. Riesgos de distribución

| Riesgo | Mitigación |
| :--- | :--- |
| SmartScreen bloquea el instalador nuevo | Certificado EV, URL estable, reputación acumulada |
| DLL secuestrada o ausente | Búsqueda junto al exe, extracción con checksum, ruta absoluta |
| Actualización corrupta | Manifiesto firmado + SHA256 + rollback al instalador anterior |
| Migración de datos irreversible | Copia previa, aviso y bloqueo de downgrade |
| Licencia incompatible en una dependencia | `cargo-deny` en CI + revisión legal |
| Antivirus marca el binario | Firma, envío a falsos positivos, documentación |
