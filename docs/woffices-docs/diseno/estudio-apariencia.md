# Estudio de apariencia — Woffices Docs

**Versión:** 0.2
**Fecha:** 2026-12-06
**Estado:** propuesta visual validada en el prototipo
**Referencias:** [Prototipo navegable](prototipo/index.html) · [Vistas](vistas.md) · [UI/UX](../04-ui-ux.md)

## 1. Intención

Woffices Docs no es un gestor de archivos con apariencia de panel de control. Es una **sala de lectura editorial**: un lugar silencioso donde los documentos son los protagonistas, la interfaz se retira y el color sirve para orientar, no para decorar.

La dirección visual se resume en una frase:

> **Papel cálido sobre obsidiana, un solo acento cobalto y jerarquía construida con tipografía y espacio.**

Todo lo demás —tarjetas, sombras, iconos— existe para que esa frase se sostenga en pantalla.

## 2. Principios

| Principio | Consecuencia visual |
| :--- | :--- |
| **El documento manda** | Portadas grandes, cromo mínimo, lector a pantalla completa. |
| **Calma, no frialdad** | Neutros con una pizca de azul; papel cálido en lugar de blanco clínico. |
| **Un solo acento** | El cobalto marca foco, selección y acción; nunca compite con las portadas. |
| **Jerarquía tipográfica** | Títulos en serif editorial; cuerpo en sans del sistema; rutas en mono. |
| **Superficies honestas** | Bordes de 1 px, sombras suaves, sin cristal, sin degradados decorativos. |
| **Estado legible sin color** | Cada estado tiene texto e icono además de tono. |

## 3. La metáfora y sus límites

La metáfora es la de una biblioteca física: lomos tintados, papel, estanterías, una mesa de lectura. Se aplica en:

- La **portada** de cada documento, que parece un objeto impreso.
- El **marco de papel** del lector, con lomo y sombra.
- Los **tintes** de portada, que funcionan como tejuelos de biblioteca.

No se aplica en:

- La navegación, que es digital y directa: sidebar, búsqueda, filtros.
- Los estados del sistema, que usan color semántico y texto.
- El cromo de la aplicación, que no imita madera, cuero ni metal.

La metáfora da temperatura; no debe convertirse en skeuomorfismo.

## 4. Color

### 4.1 Tema oscuro (predeterminado)

| Token | Valor | Uso |
| :--- | :--- | :--- |
| `--bg-canvas` | `#0b0d12` | Fondo de la aplicación |
| `--bg-surface` | `#14171e` | Barras y paneles |
| `--bg-card` | `#1b1f28` | Tarjetas y superficies elevadas |
| `--bg-subtle` | `#232834` | Inputs, chips, esqueletos |
| `--bg-hover` | `#2d3443` | Hover de controles |
| `--bg-active` | `#323a4c` | Estado pulsado |
| `--border-subtle` | `#2e3442` | Separadores |
| `--border-card` | `#3a4254` | Bordes de tarjeta |
| `--border-strong` | `#505e78` | Bordes enfocados o énfasis |
| `--text-primary` | `#f4f5f7` | Títulos y texto principal |
| `--text-secondary` | `#b8bec8` | Autor, metadatos |
| `--text-muted` | `#9098a6` | Ayudas y etiquetas |
| `--accent` | `#3b82f6` | Foco, selección, enlaces |
| `--accent-fill` | `#2563eb` | Relleno de acción primaria |
| `--accent-fill-hover` | `#1d4ed8` | Hover de acción primaria |
| `--accent-text` | `#6eaafc` | Texto de acento sobre fondo oscuro |
| `--focus` | `#93c5fd` | Anillo de foco |
| `--success` | `#34d399` | Indexado, completado |
| `--warning` | `#fbbf24` | Extrayendo, sin texto |
| `--danger` | `#f87171` | Error, archivo faltante |
| `--danger-fill` | `#b91c1c` | Botón destructivo |

### 4.2 Tema claro

| Token | Valor | Uso |
| :--- | :--- | :--- |
| `--bg-canvas` | `#f6f5f2` | Fondo cálido, nunca blanco puro |
| `--bg-surface` | `#fffffe` | Barras y paneles |
| `--bg-card` | `#fcfbf9` | Tarjetas |
| `--bg-subtle` | `#eeede9` | Inputs y chips |
| `--bg-hover` | `#e6e4de` | Hover |
| `--bg-active` | `#dddad2` | Pulsado |
| `--border-subtle` | `#dddad3` | Separadores |
| `--border-card` | `#cecac1` | Bordes |
| `--border-strong` | `#b0aba0` | Énfasis |
| `--text-primary` | `#1a1c20` | Títulos |
| `--text-secondary` | `#4a4d55` | Metadatos |
| `--text-muted` | `#6a6e77` | Ayudas |
| `--accent` | `#2563eb` | Acento y acción primaria |
| `--accent-fill` | `#2563eb` | Relleno de acción primaria |
| `--accent-fill-hover` | `#1d4ed8` | Hover |
| `--focus` | `#1d4ed8` | Anillo de foco |
| `--success` | `#047857` | Indexado |
| `--warning` | `#92400e` | Aviso |
| `--danger` | `#b91c1c` | Error |

El tema claro se elige con fondo marfil y texto casi negro; no es una inversión mecánica del oscuro. Las sombras cambian de negro a marrón translúcido para no ensuciar el papel.

### 4.3 Acento: dos tonos con trabajos distintos

El sistema separa **acento de interfaz** y **relleno de acción**:

- `--accent` (`#3b82f6` en oscuro) se usa para foco, selección, enlaces y detalles. Nunca lleva texto blanco encima.
- `--accent-fill` (`#2563eb`) es el fondo de los botones primarios con texto blanco. Blanco sobre `#3b82f6` da 3,68:1 y **no cumple AA**; blanco sobre `#2563eb` da 5,17:1.

Esta distinción es deliberada y debe conservarse en egui: un mismo azul no puede servir para todo.

### 4.4 Papel del lector

El lector tiene su propia tríada de papel, independiente del tema de la interfaz:

| Token | Claro | Sepia | Oscuro |
| :--- | :--- | :--- | :--- |
| Papel | `#f4efe4` | `#efdfc2` | `#22252b` |
| Tinta | `#23262c` | `#3a2f22` | `#e8e4da` |
| Texto secundario | `#6b6458` | `#6d5b42` | `#a6a29a` |
| Regla | `rgba(35,38,44,.16)` | `rgba(58,47,34,.18)` | `rgba(232,228,218,.14)` |

La interfaz y la hoja se eligen por separado: se puede leer en sepia con la aplicación en oscuro. Los tres temas de hoja se ofrecen en el lector y en Ajustes.

### 4.5 Tintes de portada

Seis tintes de baja saturación, pensados como tejuelos:

| Tinte | Lomo | Papel |
| :--- | :--- | :--- |
| Ocre | `#a97b3f` | `#f4ecd9` |
| Salvia | `#6f8561` | `#eef1e6` |
| Pizarra | `#5a7892` | `#eaeff3` |
| Arcilla | `#b06f57` | `#f5e9e2` |
| Ciruela | `#8a6178` | `#f2eaf0` |
| Arena | `#a3915f` | `#f3eddf` |

El tinte se asigna de forma estable por documento (hash del identificador) o por tipo documental cuando el dato existe. No se elige al azar en cada render.

### 4.6 Contraste medido

| Par | Ratio | Cumple |
| :--- | ---: | :--- |
| Texto principal / lienzo oscuro | 17,53:1 | AAA |
| Texto secundario / tarjeta | 8,44:1 | AAA |
| Texto muted / superficie | 5,74:1 | AA |
| Acento / lienzo | 5,24:1 | AA |
| Blanco / relleno de acento | 5,17:1 | AA |
| Tinta / papel del lector | 13,22:1 | AAA |
| Foco / lienzo | 10,70:1 | AAA |
| Tintes de portada / tinta | 6,77–9,11:1 | AA |
| Blanco / acento `#3b82f6` | 3,68:1 | **No usar** |

La tabla se replica en el *Kit de interfaz* del prototipo para que cualquier cambio de token se revise contra ella.

## 5. Tipografía

| Rol | Fuente | Tamaño / línea | Uso |
| :--- | :--- | :--- | :--- |
| `display` | Georgia | 31 / 36 | Títulos editoriales y portadas |
| `title` | Georgia | 21 / 27 | Títulos de vista |
| `h2` | Georgia | 17 / 23 | Encabezados de sección |
| `body` | Segoe UI Variable | 13 / 20 | Texto general |
| `body-strong` | Segoe UI Variable | 13 / 20 · 600 | Títulos de tarjeta |
| `caption` | Segoe UI Variable | 10 / 15 · 600 | Versalitas, etiquetas |
| `mono` | Cascadia Mono | 10 / 16 | Rutas, metadatos técnicos |

Decisiones:

- **Serif solo en contenido editorial.** Georgia está en Windows y no requiere descarga. Da temperatura sin coste de arranque.
- **Sans del sistema para la interfaz.** Segoe UI Variable mantiene la app integrada en Windows y resuelve bien el escalado.
- **Mono para rutas y atajos.** Cascadia Mono aporta precisión técnica y evita ambigüedad en rutas.
- **Sin fuentes externas.** El MVP no descarga tipografías ni depende de la red.

Las versalitas se construyen con mayúsculas, `letter-spacing` y tamaño reducido; no se usa `font-variant: small-caps` porque su render varía entre sistemas.

## 6. Espacio, radios y elevación

- Escala base 4: `4, 6, 8, 12, 16, 20, 24, 32, 48`.
- Radios: `4` detalles, `8` controles, `10` tarjetas, `12` paneles, `999` píldoras.
- Bordes: 1 px; el énfasis se logra con contraste, no con grosor.
- Densidad cómoda por defecto; la compacta reduce altura de fila y separación, no el tamaño del texto.

| Sombra | Uso |
| :--- | :--- |
| `--shadow-cover` | Portada sobre la retícula |
| `--shadow-pop` | Menús, paleta, detalles |
| `--shadow-sheet` | Hoja del lector |

Las sombras son amplias y de baja opacidad; nunca hay halos de color ni `box-shadow` de acento.

## 7. Iconografía

- Juego Phosphor, peso Regular: trazo lineal, esquinas redondeadas, caja de 24 × 24; en pantalla, 13–30 px según el contexto.
- Un solo juego coherente; no se mezclan familias.
- Los iconos nunca sustituyen a una etiqueta en acciones destructivas o poco frecuentes.
- Sin emojis en la interfaz, ni siquiera en estados vacíos o avisos.
- Los iconos decorativos llevan `aria-hidden`; los funcionales, `aria-label` y `title`.

## 8. Portadas: facsímil tipográfico

### 8.1 Por qué un facsímil

En producción, la portada será la **miniatura real de la página 1**, renderizada con PDFium y cacheada. Mientras no exista caché —o en el prototipo— se usa un **facsímil tipográfico**: una composición de papel, lomo y texto que representa el tipo documental sin inventar una imagen.

Esto evita tres problemas:

1. Depender de imágenes externas o de red.
2. Mostrar portadas falsas indistinguibles de un PDF real.
3. Un mismo patrón genérico para todos los documentos.

### 8.2 Plantillas

| Tipo | Composición |
| :--- | :--- |
| **Informe** | Kicker institucional, título serif, deck, bloque de datos y regla |
| **Contrato** | Doble columna, cláusulas numeradas, espacio de firma |
| **Manual** | Numeración de sección, avisos, diagrama lineal |
| **Académico** | Institución, título largo, resumen y palabras clave |
| **Factura** | Cabecera fiscal, tabla de importes, total destacado |
| **Novela** | Título centrado, autor, textura de papel y pocas líneas |
| **Plano** | Caja de mapa, leyenda, título de hoja y escala |
| **Sin texto / fallback** | Trama de página y etiqueta de estado |

Cada plantilla tiene proporción de papel, margen interno y jerarquía propios; no son la misma tarjeta con distinto color.

### 8.3 Asignación y fallback

1. Si hay miniatura real en caché, se usa.
2. Si no, se usa la plantilla del tipo documental.
3. Si el tipo es desconocido, se usa el facsímil neutro con el tinte calculado por hash.
4. Si el documento falla o está sin texto, la portada lo indica con un sello de estado, no con una imagen rota.

### 8.4 Lo que no se hace

- No se generan imágenes con IA ni se descargan carátulas.
- No se usan degradados de color como sustituto de una portada.
- No se repite la misma composición para todos los tipos.

## 9. Movimiento

| Interacción | Duración | Curva |
| :--- | ---: | :--- |
| Hover, cambio de tema | 120 ms | `cubic-bezier(.2,0,0,1)` |
| Portada, panel de detalles | 160 ms | idem |
| Progreso, paleta | 220 ms | idem |
| Movimiento reducido | 0,001 ms | sin desplazamiento suave |

Reglas:

- Ninguna animación bloquea la entrada ni supera 220 ms.
- El movimiento explica un cambio espacial; no decora.
- Con `prefers-reduced-motion` se desactivan sombras animadas, pulsos y desplazamiento suave.

## 10. Voz y microcopy

- Directo, sin exclamaciones ni culpa: «No se pudo leer el archivo», no «¡Ups! Algo salió mal».
- Los estados explican **qué pasa** y **qué puede hacer el usuario**.
- Las acciones destructivas dicen exactamente qué se borra y qué no: «Quitar de la biblioteca (no borra el archivo)».
- Los botones usan verbo + objeto: «Importar carpeta», «Reconciliar biblioteca», «Abrir el primero».
- Sin jargon innecesario: «Índice», no «pipeline de ingesta».

## 11. Accesibilidad visual

- Contraste AA mínimo en todos los pares; AAA en texto principal y foco.
- El foco visible es un anillo de 2 px con `outline-offset: 2px`, nunca `outline: none` sin sustituto.
- Los estados usan color **y** texto **y** icono.
- Los objetivos táctiles tienen al menos 32 × 32 px (28 px en compacto con separación).
- El lector respeta el tamaño de texto del sistema y el zoom hasta 200 %.
- Las tablas y listas conservan semántica; los `div` con rol solo cuando no hay elemento nativo.
- El modo claro no es la única alternativa: ambos temas se validan por separado.

## 12. Lo que este sistema evita

| Anti-patrón | Por qué se rechaza |
| :--- | :--- |
| Gradientes morados genéricos | Asocian la app a una plantilla, no a una biblioteca. |
| Glassmorphism y desenfoques | Reducen legibilidad y cuestan rendimiento en egui. |
| Emojis como iconos | Inconsistentes entre sistemas y difíciles de alinear. |
| Tarjetas dentro de tarjetas | Ruido visual y jerarquía falsa. |
| Imágenes externas o avatares | Dependencia de red y riesgo de contenido no relacionado. |
| Sombras de color y halos | Completan con el acento y rompen la calma. |
| Texto en gris claro sobre blanco | Falla AA con frecuencia. |
| Animaciones largas o rebotes | Distraen de la lectura. |

## 13. Traducción a egui

El prototipo es HTML/CSS por velocidad de iteración, pero los valores están pensados para trasladarse a egui sin reinterpretación:

| Concepto web | Equivalente egui |
| :--- | :--- |
| Variables CSS | Struct `Theme` con campos `Color32` |
| `font-family` | `FontDefinitions` con Georgia/Segoe UI/Cascadia Mono |
| `box-shadow` | `epaint::Shadow` en `Frame` |
| `border-radius` | `Rounding` |
| `--t-*` | `ctx.animate_bool_with_time` |
| Grid responsive | `egui::Grid` + cálculo de columnas por ancho |
| Foco `:focus-visible` | `Response::has_focus()` + trazo de 2 px |
| `prefers-reduced-motion` | Ajuste de configuración > 0 |

Los nombres de token se conservan (`bg_canvas`, `text_muted`, `accent_fill`) para que el estudio y el código hablen el mismo idioma.

## 14. Validación

- [x] Contraste calculado y registrado para los pares críticos.
- [x] Ambos temas revisados en biblioteca, lector, ajustes y onboarding.
- [x] Sin imágenes externas, fuentes descargadas ni emojis.
- [x] Portadas diferenciadas por tipo documental, con fallback explícito.
- [x] Movimiento reducido y foco visible implementados en el prototipo.
- [x] Responsive comprobado a 1440, 1280, 1024, 760, 600 y 480 px.
- [ ] Revisión visual del usuario sobre el prototipo.
- [ ] Traslado de tokens a `src/theme.rs` durante M1.
