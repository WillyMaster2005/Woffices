# Design System: Impeccable Dark UI & Color Science

Los valores de esta tabla son la fuente de verdad usada en `src/theme.rs`.

## 1. Paleta (dark calibrado)

Se evitan el negro absoluto y los grises lavados para prevenir deslumbramiento y pérdida de contraste.

| Token | Hex | RGB | Uso |
| :--- | :--- | :--- | :--- |
| `BG_CANVAS` | `#0d0e12` | 13, 14, 18 | Fondo del lienzo de lectura |
| `BG_SURFACE` | `#16181e` | 22, 24, 30 | Barras de herramientas y paneles |
| `BG_CARD` | `#1c1f27` | 28, 31, 39 | Tarjetas y contenedores |
| `BG_SUBTLE` | `#242833` | 36, 40, 51 | Inputs, badges, pills de tecla |
| `BG_HOVER` | `#303645` | 48, 54, 69 | Hover de controles |
| `BORDER_SUBTLE` | `#2a2f3c` | 42, 47, 60 | Delimitadores suaves |
| `BORDER_CARD` | `#343a4a` | 52, 58, 74 | Borde de tarjetas |
| `TEXT_PRIMARY` | `#f3f4f6` | 243, 244, 246 | Títulos y valores |
| `TEXT_SECONDARY` | `#b4bac4` | 180, 186, 196 | Texto secundario |
| `TEXT_MUTED` | `#8c93a0` | 140, 147, 160 | Etiquetas y atajos |
| `ACCENT` | `#3b82f6` | 59, 130, 246 | Acciones primarias y selección |
| `ACCENT_HOVER` | `#60a5fa` | 96, 165, 250 | Hover de acento |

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
