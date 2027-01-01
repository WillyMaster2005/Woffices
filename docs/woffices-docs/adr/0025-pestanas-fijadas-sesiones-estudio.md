# ADR-0025 — Pestañas fijadas y sesiones de estudio

**Estado:** Aceptada · **Fecha:** 2026-12-31

**Contexto:** quienes estudian o trabajan con varios PDFs de referencia mantienen documentos fijos abiertos junto a lecturas temporales, y alternan entre temas completos sin querer cerrar ni reconstruir cada pestaña a mano.

**Decisión:**

1. **Pestañas fijadas (prefijo compacto en `Tabs` + `config.toml`)**
   - `Tab` incorpora `pinned: bool` y `Tabs` mantiene el invariante de prefijo `[0..pinned_count]`: `toggle_pin`, `set_pinned` y `replace_all` reagrupan preservando la pestaña activa, y `move_tab` impide cruzar la frontera entre fijadas y normales.
   - En `config.toml` (`[reader]`) se añade `#[serde(default)] pinned_tabs: Vec<PathBuf>`, validado y recortado en `normalize()` sin romper configuraciones previas.
   - En la barra superior (`titlebar.rs` / `reader/tabs.rs`), cada fijada mide `34 × 28 px`, muestra la inicial en mayúscula y una chincheta discreta (`PUSH_PIN`), sin botón `×`, separada del bloque normal por un divisor vertical.
   - Protección frente a cierre accidental: clic central, `Ctrl+W`, `Cerrar otras` y `Cerrar todas` respetan las fijadas; al abrir otro PDF desde la biblioteca con una pestaña fijada activa, se abre en una nueva pestaña. El menú contextual mantiene `Desfijar pestaña` y `Cerrar` explícitos.

2. **Sesiones de estudio (`<data_dir>/study-sessions.json`)**
   - Se persisten en JSON atómico (`annotations_export::write_text_atomic`) hasta `24` sesiones con ruta, página, zoom, scroll, `pinned` y pestaña activa, sin recargar `config.toml`.
   - El diálogo modal unificado (`woffices_ui::sessions`) se abre desde el pie del popover `n ⌄`, el menú contextual de la pestaña fija `Woffices` y la paleta `Ctrl + K`.
   - Al restaurar, se comprueba `edit_draft.is_dirty()`, se permite conservar las pestañas fijadas actuales (activo por defecto) y los archivos ausentes se omiten con aviso.

**Consecuencias:**

- Positivas: cero red, cero botones extra en la barra superior, retrocompatibilidad con `config.toml` y protección real de documentos de referencia.
- Negativas: `study-sessions.json` guarda rutas absolutas; si un PDF se mueve fuera del catálogo, al restaurar se omite con aviso en lugar de reenlazar por hash (mejora futura).
