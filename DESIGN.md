# Design System: Impeccable Dark UI & Color Science

Los valores de esta tabla son la fuente de verdad usada en `crates/woffices-ui/src/theme.rs`.

## 1. Paleta (dark obsidiana calibrado)

Se evitan el negro absoluto (`#000000`) y los grises lavados para ofrecer profundidad real cercana al negro sin deslumbramiento ni pérdida de contraste.

| Token | Hex | RGB | Uso |
| :--- | :--- | :--- | :--- |
| `BG_READER` | `#06070a` | 6, 7, 10 | Mesa de lectura profunda |
| `BG_CANVAS` | `#08090c` | 8, 9, 12 | Lienzo de la biblioteca |
| `BG_SURFACE` | `#101318` | 16, 19, 24 | Barras y paneles flotantes |
| `BG_CARD` | `#171b22` | 23, 27, 34 | Tarjetas y contenedores |
| `BG_SUBTLE` | `#1f242e` | 31, 36, 46 | Inputs, badges, pills de tecla |
| `BG_HOVER` | `#262c38` | 38, 44, 56 | Hover de controles |
| `BG_ACTIVE` | `#2e3543` | 46, 53, 67 | Estado activo/presionado |
| `BORDER_SUBTLE` | `#222630` | 34, 38, 48 | Delimitadores suaves |
| `BORDER_CARD` | `#2e3442` | 46, 52, 66 | Borde de paneles y tarjetas |
| `BORDER_STRONG` | `#404a5e` | 64, 74, 94 | Bordes de énfasis |
| `TEXT_PRIMARY` | `#f2f4f7` | 242, 244, 247 | Títulos y valores |
| `TEXT_SECONDARY` | `#b6bcc6` | 182, 188, 198 | Texto secundario |
| `TEXT_MUTED` | `#8a92a0` | 138, 146, 160 | Etiquetas y atajos |
| `ACCENT` | `#3b82f6` | 59, 130, 246 | Constante `Cobalto`: foco, selección y enlaces (sin texto blanco; el preset por defecto es `Tinta`) |
| `ACCENT_FILL` | `#2563eb` | 37, 99, 235 | Constante `Cobalto`: relleno de acción primaria |
| `ACCENT_FILL_HOVER` | `#1d4ed8` | 29, 78, 216 | Constante `Cobalto`: hover de acción primaria |
| `ACCENT_TEXT` | `#6eaafc` | 110, 170, 252 | Texto de acento sobre fondo oscuro (`Cobalto`) |

### Superficies de interfaz (`UiTheme`)

1. **`Obsidiana` (`Dark`)**: tabla anterior (negro grafito neutro calibrado).
2. **`Noche cálida` (`WarmDark`)**: carbón espresso calibrado para lectura nocturna prolongada (`BG_READER` `#0d0b09`, `BG_CANVAS` `#12100d`, `BG_SURFACE` `#181511`, `BG_CARD` `#201c16`, `BG_SUBTLE` `#28221b`, `BORDER_SUBTLE` `#332b22`, `BORDER_CARD` `#42382c`, `TEXT_PRIMARY` `#f2ece1`, `TEXT_SECONDARY` `#c2b7a6`, `TEXT_MUTED` `#9a8e7e`).
3. **`Papel claro` (`Light`)**: marfil diurno cálido (`BG_CANVAS` `#f6f5f2`, `BG_READER` `#ebe7df`, `BG_SURFACE` `#fffffe`, `BG_CARD` `#fcfbf9`, `TEXT_PRIMARY` `#1a1c20`, `TEXT_SECONDARY` `#4a4d55`, `TEXT_MUTED` `#5e626b`).
4. **`Sistema` (`System`)**: sigue la preferencia de Windows (`AppsUseLightTheme`).

### Presets de acento (`AccentPreset`)

Solo hay un acento activo a la vez (`[ui].accent` en `config.toml`), con `accent_subtle` calculado por alfa premultiplicado y contraste validado en todas las superficies (`Obsidiana`, `Noche cálida` y `Papel claro`):

- **`Tinta`** *(predeterminado)*: monocromo editorial (`#9aa4b5` / `#475061` en oscuro; `#2b303a` / `#232730` en claro). Armoniza con el icono rojo/negro/blanco de Woffices y cede protagonismo a las portadas.
- **`Cobalto`**: azul equilibrado (`#3b82f6` / `#2563eb` en oscuro; `#2563eb` en claro).
- **`Salvia`**: verde bosque sereno (`#3f9e7a` / `#246850` en oscuro; `#246850` en claro).
- **`Ámbar`**: ocre de encuadernación (`#d48a2a` / `#9a5a13` en oscuro; `#9a5a13` en claro).

> Nota: `Visuals::override_text_color` se deja en `None` para no anular los colores explícitos de `RichText` ni el `fg_stroke` de los widgets no interactivos.

## 2. Modos de lectura de la hoja

1. **Claro (Original)**: renderizado sin transformar.
2. **Oscuro Suave**: remapeo de luminancia; blanco → `#1e2025`, negro → `#dbe0e8`.
3. **Oscuro Invertido**: `(255-R, 255-G, 255-B)`.
4. **Sepia**: matriz sepia clásica con clamp a 255.

## 3. Tipografía y ritmo
- Personalidad tipográfica (`[ui].font`):
  - **`Moderna`** (`modern`, *predeterminado*): estética neo-grotesca unificada con `Inter` estática SIL OFL 1.1 (`Regular` / `SemiBold` / `Bold`, exclusiva para la UI — no se expone en el editor PDF) y `JetBrains Mono` para metadatos y rutas.
  - **`Editorial`** (`editorial`): fuentes SIL OFL 1.1 embebidas (`Lora` Regular/Bold para títulos, `Open Sans` Regular/Bold para interfaz y `JetBrains Mono` para metadatos y rutas), con las del sistema como respaldo.
  - **`Sistema`**: fuentes nativas de Windows (`Georgia` Regular/Bold, `Segoe UI Variable` / `Segoe UI` con pesos estáticos `SemiBold` / `Bold`, y `Cascadia Mono` / `Consolas`).
- Familias de peso real (`SERIF_FAMILY`, `DISPLAY_BOLD_FAMILY`, `UI_SEMIBOLD_FAMILY`, `UI_BOLD_FAMILY`): `egui 0.29` no sintetiza negrita con `.strong()`, por lo que los títulos y encabezados usan `Theme::display_bold`, `Theme::semibold` y `Theme::bold` con respaldo automático del icono Phosphor.
- Grilla base: 4 / 8 / 16 px.
- Espaciado de ítems: 8 px; padding de botón: 10 × 6 px (igual en los dos temas).
- Rounding: escala armónica `4 / 8 / 10 / 14 / 18 / 999 px` (`RADIUS_XS`, `RADIUS_SM`, `RADIUS_CONTROL`, `RADIUS_CARD`, `RADIUS_PANEL`, `RADIUS_PILL`) compartida en ambos temas.
- Barras de desplazamiento flotantes, finas y silenciosas (`3.5 px` en reposo, `6 px` al pasar el cursor, mínimo `44 px`, margen de `2 px`, sin pista opaca) con `scroll_gutter` en paneles laterales y contraste verificado en las tres superficies.
- Barras del sistema con una regla de 1 px en el borde que toca el contenido, no un marco completo.
- Barra de título sin marco (`TITLEBAR_HEIGHT = 30.0`) con pestañas integradas, paneles laterales planos continuos (Opción B sobre `BG_CANVAS` con divisoria única de `1 px`) y modo libro (*Hojear*, `ADR-0024`) con lomo editorial sutil.
- Relieve físico discreto: línea de luz superior de 1 px (`paint_top_highlight`) en los 16 diálogos modales unificados (`modal_dialog`) y tarjetas flotantes, más doble sombra ambiental con pliegue de lomo de 1 px en las portadas reales de la biblioteca.
- Menús flotantes y popovers unificados con `context_menu_frame` / `styled_popup_below_widget` (superficie `BG_SURFACE`, borde `BORDER_CARD`, radio `RADIUS_CARD`, padding `6 px`).
- Tarjetas de al menos `186 px` (`MIN_CELL = 186.0`; `152.0 px` en densidad compacta): menos columnas y más grandes en ventanas anchas.
- Las filas incompletas de la cuadrícula se centran.
- Separación entre páginas en el flujo continuo: `PAGE_GAP = 20.0 px` (`CANVAS_TOP_MARGIN = 24.0 px`; `SPREAD_GAP = 16.0 px` en doble página).
- Sombra suave dinámica bajo cada hoja (`24.0 + motion.abs() * 10.0 px` de blur en el lector; `24.0 px` en modo libro; `28.0 px` en `visuals.window_shadow`) para dar profundidad física.
