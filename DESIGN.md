# Design System: Impeccable Dark UI & Color Science

Los valores de esta tabla son la fuente de verdad usada en `src/theme.rs`.

## 1. Paleta (dark obsidiana calibrado)

Se evitan el negro absoluto (`#000000`) y los grises lavados para ofrecer profundidad real cercana al negro sin deslumbramiento ni pérdida de contraste.

| Token | Hex | RGB | Uso |
| :--- | :--- | :--- | :--- |
| `BG_READER` | `#06070a` | 6, 7, 10 | Mesa de lectura profunda |
| `BG_CANVAS` | `#08090c` | 8, 9, 12 | Lienzo de la biblioteca |
| `BG_SURFACE` | `#0d0f13` | 13, 15, 19 | Barras y paneles flotantes |
| `BG_CARD` | `#13161c` | 19, 22, 28 | Tarjetas y contenedores |
| `BG_SUBTLE` | `#1a1e26` | 26, 30, 38 | Inputs, badges, pills de tecla |
| `BG_HOVER` | `#222732` | 34, 39, 50 | Hover de controles |
| `BG_ACTIVE` | `#282e3b` | 40, 46, 59 | Estado activo/presionado |
| `BORDER_SUBTLE` | `#222630` | 34, 38, 48 | Delimitadores suaves |
| `BORDER_CARD` | `#2e3442` | 46, 52, 66 | Borde de paneles y tarjetas |
| `BORDER_STRONG` | `#404a5e` | 64, 74, 94 | Bordes de énfasis |
| `TEXT_PRIMARY` | `#f2f4f7` | 242, 244, 247 | Títulos y valores |
| `TEXT_SECONDARY` | `#b6bcc6` | 182, 188, 198 | Texto secundario |
| `TEXT_MUTED` | `#8a92a0` | 138, 146, 160 | Etiquetas y atajos |
| `ACCENT` | `#3b82f6` | 59, 130, 246 | Foco, selección y enlaces (sin texto blanco) |
| `ACCENT_FILL` | `#2563eb` | 37, 99, 235 | Relleno de acción primaria |
| `ACCENT_FILL_HOVER` | `#1d4ed8` | 29, 78, 216 | Hover de acción primaria |
| `ACCENT_TEXT` | `#6eaafc` | 110, 170, 252 | Texto de acento sobre fondo oscuro (`Cobalto`) |

### Presets de acento (`AccentPreset`)

Solo hay un acento activo a la vez (`[ui].accent` en `config.toml`), con `accent_subtle` calculado por alfa premultiplicado y contraste validado en ambos temas:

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
- Grilla base: 4 / 8 / 16 px.
- Espaciado de ítems: 8 px; padding de botón: 10 × 6 px (igual en los dos temas).
- Rounding: escala armónica `4 / 8 / 10 / 14 / 18 / 999 px` (`RADIUS_XS`, `RADIUS_SM`, `RADIUS_CONTROL`, `RADIUS_CARD`, `RADIUS_PANEL`, `RADIUS_PILL`) compartida en ambos temas.
- Barras de desplazamiento flotantes, delgadas (`3 px` en reposo, `7 px` en hover) y redondeadas según el tema.
- Barras del sistema con una regla de 1 px en el borde que toca el contenido, no un marco completo.
- Tarjetas de al menos 208 px: menos columnas y más grandes en ventanas anchas.
- Las filas incompletas de la cuadrícula se centran.
- Separación entre páginas en el flujo continuo: 32 px (8 px de aire + pastilla de página).
- Sombra suave de 28 px de blur bajo cada hoja para dar profundidad física.
