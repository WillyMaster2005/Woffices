# 04 — UI/UX

> **Nota de versión (0.2).** Este documento fija las decisiones de UI/UX; la especificación visual detallada vive en el [estudio de apariencia](diseno/estudio-apariencia.md), las pantallas en [vistas](diseno/vistas.md) y la maqueta interactiva en el [prototipo](diseno/prototipo/README.md). Las medidas y tokens siguientes coinciden con el prototipo validado.

## 1. Principios de interfaz

| Principio | Aplicación |
| :--- | :--- |
| **Contenido primero** | La biblioteca muestra documentos, no cromo. El lector ocupa toda la ventana. |
| **Calma visual** | Superficies oscuras calibradas, un solo acento y jerarquía por tipografía, no por cajas. |
| **Teclado primero** | Toda acción tiene atajo y la paleta de comandos cubre el 100 % de las acciones. |
| **Sin modales innecesarios** | Los flujos ocurren en panel o en línea; solo se confirma lo destructivo. |
| **Estado siempre visible** | Indexación, errores y progreso se muestran sin interrumpir. |
| **Predecible** | Misma posición, mismos atajos, mismos estados en todas las vistas. |

## 2. Mapa de navegación

```mermaid
flowchart LR
    A[Biblioteca] -->|Enter / doble clic| B[Lector]
    A --> C[Resultados de búsqueda]
    C -->|Enter| B
    A --> D[Panel de detalles]
    D -->|Abrir| B
    B -->|Esc / Alt+←| A
    A --> E[Ajustes]
    B --> F[Índice del documento]
    A --> G[Paleta de comandos]
```

Vistas principales:

1. **Biblioteca:** navegación por todas, recientes, favoritos, sin leer, etiquetas y estados.
2. **Resultados:** misma retícula, con snippet y filtros activos.
3. **Lector:** documento a pantalla completa con barra compacta.
4. **Ajustes:** raíces, exclusiones, apariencia, idioma, mantenimiento.
5. **Onboarding:** solo primera ejecución.

## 3. Layout

### 3.1 Biblioteca (ventana ≥ 1024×640)

```text
┌──────────────────────────────────────────────────────────────────────┐
│  ⌕ Buscar en la biblioteca…  Ctrl+K        [+ Importar]  [▦] [☰]    │ 56 px
├──────────────┬───────────────────────────────────────────────────────┤
│  BIBLIOTECA  │  Recientes                              12 documentos   │
│  Todas   1.2k│  ┌──────────┐ ┌──────────┐ ┌──────────┐ ┌──────────┐  │
│  Recientes   │  │ portada  │ │ portada  │ │ portada  │ │ portada  │  │
│  Favoritos   │  │          │ │          │ │          │ │          │  │
│  Sin leer    │  └──────────┘ └──────────┘ └──────────┘ └──────────┘  │
│              │   Título       Título       Título       Título       │
│  ETIQUETAS   │   Autor · 24 p Autor · 8 p  Autor · 102 p Autor · 5 p  │
│  ● facturas  │                                                       │
│  ● papers    │  ┌──────────┐ ┌──────────┐                           │
│  ● apuntes   │  │ portada  │ │ portada  │                           │
│              │  └──────────┘ └──────────┘                           │
│  ESTADO      │                                                       │
│  Fallidos 3  │                                                       │
│  Faltantes 1 │                                                       │
├──────────────┴───────────────────────────────────────────────────────┤
│  1.234 documentos · 3 fallidos · Indexando 12 de 480 ▓▓▓░░░░░  28 px │
└──────────────────────────────────────────────────────────────────────┘
```

- **Sidebar:** 248 px fijos, raíl de 64 px entre 1180 y 861 px y cajón por debajo de 860 px.
- **Retícula:** tarjetas de 168 px de ancho mínimo (173 px reales con 1000 px de ventana), separación de 16 px, virtualizada.
- **Barra de estado:** conteo, tareas en curso y acceso a diagnóstico.
- **Selectores «Lista / Cuadrícula»:** en esta build van junto al título de la
  sección, no pegados al borde derecho de la barra superior. En un equipo con
  escala alta la ventana puede quedar más ancha que la pantalla y el borde
  derecho no se veía, así que el selector desaparecía.
- **Orden:** el selector de la cabecera ofrece «Más recientes», «Título (A-Z)»,
  «Más páginas», «Tamaño» y «Fecha de alta»; lo aplica el query object del
  catálogo (`SortKey`), no la vista. El subtítulo de la cabecera repite el orden
  activo.
- **Estado:** la barra lateral muestra «Fallidos» y «Faltantes» con su recuento y
  filtra la lista al pulsarlos.
- **Etiquetas:** la barra lateral lista las etiquetas con su recuento (siete y
  «Ver n más»), y al pulsarlas filtran la lista con `DocumentFilter.tag`. El
  panel de detalles permite quitar una etiqueta con «×» y añadir otra con
  `Enter`. Las etiquetas se guardan en la ficha del catálogo y van después de las
  acciones para que «Abrir documento» no quede bajo el pliegue en ventanas bajas.
- **Tipografía:** títulos de vista en Georgia (serif), interfaz en Segoe UI y
  rutas en Consolas. Se leen del directorio de fuentes de Windows al arrancar
  (`apps/woffices/src/fonts.rs`) y nunca se descargan; si falta alguna, egui usa
  su fuente por defecto y los títulos vuelven a la sans.
- **Filas de la barra lateral:** etiqueta a la izquierda y recuento a la derecha;
  el elemento activo lleva fondo de acento suave y barra de acento de 2 px.
- **Logotipo:** la marca de la esquina superior izquierda es
  `assets/logo-woffices.webp`, embebida en el binario. Se dibuja a 36 px junto al
  nombre y es también el icono de la ventana y de la barra de tareas.
- **Ajustes:** botón con engranaje en la barra superior, junto al tema. Abre la
  pantalla de ajustes con el mismo destino que `Ctrl ,` y la paleta.
- **Panel de detalles:** 368 px a la derecha, opcional, con portada, metadatos y
  etiquetas. Un clic en la ficha lo abre, `Enter` abre el documento y `Esc` lo
  cierra. Mientras el foco está en un campo de texto, `Enter` y `Esc` son del
  campo. Si hay una lectura guardada, el panel muestra «Continuar en la página n»
  encima de las acciones. Es un enlace: al pulsarlo se abre el documento y se
  sigue en esa página. El texto avisa de dónde se retoma antes de abrir.

### 3.2 Lector

```text
┌──────────────────────────────────────────────────────────────────────┐
│ ←  documento.pdf        ‹ 12/240 ›   − 100 % +   ☀ ▾   ⤢   ⋯       │ 52 px
├──────────────────────────────────────────────────────────────────────┤
│                                                                      │
│                     ┌────────────────────────┐                       │
│                     │                        │                       │
│                     │        página          │                       │
│                     │                        │                       │
│                     └────────────────────────┘                       │
│                                32 px                                 │
│                     ┌────────────────────────┐                       │
│                     │     página siguiente   │                       │
│                     └────────────────────────┘                       │
└──────────────────────────────────────────────────────────────────────┘
```

- Barra compacta de 52 px que se oculta al hacer scroll y reaparece al mover el ratón al borde superior.
- La barra tiene cuatro bloques: acciones del documento, páginas, zoom y tema de hoja. Si no caben en una fila, los últimos pasan a la siguiente en vez de cortarse por el borde; el nombre del archivo se dibuja al final solo si sobra sitio.
- Índice lateral opcional (280 px) que se abre con `I`; `Tab` sigue moviendo el foco entre controles.
- **Pestañas:** debajo de la barra del lector hay una barra de pestañas, una por PDF abierto. La activa lleva fondo de tarjeta y subrayado de acento; las demás, texto atenuado. El título se recorta con puntos suspensivos y el tooltip muestra la ruta completa. A la derecha, el botón `+` abre un PDF en una pestaña nueva. La `X` de cada pestaña la cierra; al cerrar la última, se vuelve a la biblioteca. Con muchas pestañas, la barra se desplaza en horizontal y `+` no se mueve. `Ctrl+Tab` pasa a la siguiente y `Ctrl+W` cierra la activa.
- **Seleccionar y copiar texto:** arrastrar con el botón izquierdo sobre una hoja selecciona sus caracteres y los marca con el color de acento; `Ctrl+C` copia la selección como texto normal, con espacios y saltos de línea reconstruidos. La selección puede cruzar a las hojas siguientes o anteriores: las hojas intermedias se copian enteras y cada hoja empieza en un renglón nuevo. Si el puntero llega al borde de arriba o de abajo mientras se arrastra, el documento se desplaza solo y la selección sigue creciendo; al soltar, se detiene. El doble clic elige la palabra y el triple clic el renglón. `Ctrl+A` selecciona todo el documento y su texto se pide por tandas, sin bloquear el lector. El clic derecho abre un menú pequeño con «Copiar» y «Seleccionar todo». Al copiar aparece un aviso breve abajo, «Texto copiado», que se va solo. Las hojas escaneadas sin OCR no tienen texto que copiar. La rueda sigue desplazando el documento; el arrastre sobre la hoja ya no lo desplaza.
- **Buscar en el documento:** `Ctrl F` abre una barra bajo la barra del lector con lupa, campo, contador, anterior, siguiente y cerrar. La búsqueda no distingue mayúsculas y cuenta las coincidencias del documento abierto («3 de 17», «Sin resultados», «Buscando…»). `Intro` salta a la siguiente y `Mayús+Intro` a la anterior mientras el campo tiene el foco; al llegar al final, sigue por el principio. Cada salto lleva la página de la coincidencia a la vista y la marca sobre la hoja; todas las coincidencias de la página se resaltan y la activa lleva un borde. `Esc` cierra la barra antes de volver a la biblioteca.
- La hoja conserva la sombra suave y el fondo que acompaña su tonalidad ([estudio de apariencia](diseno/estudio-apariencia.md#44-papel-del-lector)).
- **Continuar leyendo:** al reabrir un documento, el lector recupera página,
  desplazamiento y zoom guardados en la tabla `reading_state` (RF-LEC-03). Se
  guardan al volver a la biblioteca, al abrir otro documento y al cerrar la
  ventana. `[reader] restore_position = false` desactiva la función.
  Una posición imposible (página fuera del documento o zoom no finito) se
  recorta al rango válido en lugar de fallar.

### 3.3 Densidad

| Modo | Tarjeta | Uso |
| :--- | :--- | :--- |
| Cómoda (por defecto) | Portada de proporción de papel, tarjeta ≈ 173 × 250 px según ancho | Lectura y exploración |
| Compacta | Fila de 67 px con miniatura 40 × 52 | Bibliotecas grandes y escaneo rápido |

## 4. Design system

### 4.1 Tokens semánticos — tema oscuro

La paleta base proviene del [estudio de apariencia](diseno/estudio-apariencia.md#41-tema-oscuro-predeterminado); aquí se resumen los tokens que consume la UI.

| Token | Hex | Uso |
| :--- | :--- | :--- |
| `bg.canvas` | `#0d0e12` | Fondo de la aplicación |
| `bg.surface` | `#16181e` | Barras y paneles |
| `bg.card` | `#1c1f27` | Tarjetas de documento |
| `bg.subtle` | `#242833` | Inputs, chips, skeletons |
| `bg.hover` | `#303645` | Hover de controles |
| `bg.active` | `#343b4a` | Estado pulsado |
| `border.subtle` | `#2a2f3c` | Separadores |
| `border.card` | `#343a4a` | Bordes de tarjeta |
| `border.strong` | `#465066` | Bordes enfocados o de énfasis |
| `text.primary` | `#f3f4f6` | Títulos |
| `text.secondary` | `#b4bac4` | Autor y metadatos |
| `text.muted` | `#8c93a0` | Etiquetas y ayudas |
| `accent` | `#3b82f6` | Foco, selección y enlaces; nunca con texto blanco encima |
| `accent.fill` | `#2563eb` | Relleno de la acción primaria (blanco encima: 5,17:1) |
| `accent.fillHover` | `#1d4ed8` | Hover de la acción primaria |
| `accent.text` | `#60a5fa` | Texto de acento sobre fondo oscuro |
| `focus` | `#93c5fd` | Anillo de foco (2 px) |
| `success` | `#34d399` | Listo / indexado |
| `warning` | `#fbbf24` | Sin texto / obsoleto |
| `danger` | `#f87171` | Fallido / destructivo |
| `danger.fill` | `#b91c1c` | Botón destructivo |

La separación entre `accent` y `accent.fill` es deliberada: blanco sobre `#3b82f6` solo alcanza 3,68:1 y no cumple AA. Los botones primarios usan `accent.fill`; el acento puro queda para foco, selección y detalles.

### 4.2 Tokens semánticos — tema claro

| Token | Hex | Uso |
| :--- | :--- | :--- |
| `bg.canvas` | `#f5f4f1` | Fondo cálido, no blanco puro |
| `bg.surface` | `#ffffff` | Barras y paneles |
| `bg.card` | `#fbfaf8` | Tarjetas |
| `bg.subtle` | `#ecebe7` | Inputs y chips |
| `bg.hover` | `#e2e0da` | Hover |
| `border.subtle` | `#d9d6cf` | Separadores |
| `border.card` | `#c9c5bc` | Bordes |
| `text.primary` | `#1b1c1f` | Títulos |
| `text.secondary` | `#4a4c52` | Metadatos |
| `text.muted` | `#6f727a` | Ayudas |
| `accent` | `#2563eb` | Foco, selección y acción primaria |
| `accent.fill` | `#2563eb` | Relleno de la acción primaria |
| `accent.fillHover` | `#1d4ed8` | Hover |
| `focus` | `#1d4ed8` | Anillo de foco |
| `success` | `#047857` | Listo |
| `warning` | `#92400e` | Aviso |
| `danger` | `#b91c1c` | Error |

El cambio de tema se hace con el botón de sol/luna de la barra superior. Las
vistas no leen colores fijos: piden el token a `Theme` (`Theme::bg_card()`,
`Theme::text_primary()`, …), que devuelve el valor de la paleta activa. La
preferencia se guarda en `config.toml` (`[ui] theme`) y se aplica al arrancar;
`system` se trata como oscuro hasta que la app siga al sistema operativo.

### 4.3 Tipografía

| Rol | Fuente | Tamaño / altura | Peso | Uso |
| :--- | :--- | :--- | :--- | :--- |
| `display` | Georgia | 31 / 36 | 400 | Títulos editoriales y portadas |
| `title` | Georgia | 21 / 27 | 400 | Encabezados de vista |
| `h2` | Georgia | 17 / 23 | 400 | Encabezados de sección |
| `caption` | Segoe UI Variable | 10 / 15 | 600 | Versalitas, badges y ayudas |
| `body` | Segoe UI Variable | 13 / 20 | 400 | Texto general |
| `body-strong` | Segoe UI Variable | 13 / 20 | 600 | Títulos de tarjeta |
| `mono` | Cascadia Mono | 10 / 16 | 400 | Rutas y metadatos técnicos |

La serif **Georgia** se reserva para el contenido editorial (títulos, portadas, lector); la interfaz usa **Segoe UI Variable** y las rutas/atajos **Cascadia Mono**. Las tres están en Windows: no se descargan fuentes en runtime. Las versalitas se construyen con mayúsculas, `letter-spacing` y tamaño reducido, no con `font-variant: small-caps`.

### 4.4 Espaciado, radios y elevación

- Escala base 4: `4, 6, 8, 12, 16, 20, 24, 32, 48`.
- Radios: `3` detalles, `6` controles (igual en los dos temas), `7` tarjetas, `10` paneles, `999` píldoras.
- Bordes: 1 px; nunca sombras duras. El énfasis se logra con contraste, no con grosor.
- Sombras amplias y de baja opacidad: `shadow.cover` para portadas, `shadow.pop` para menús/paleta/detalles y `shadow.sheet` para la hoja del lector. Nunca halos de color.
- **Sin fondo translúcido.** Se probó Mica de Windows 11 y se descartó: DWM entrega un color plano, no el escritorio desenfocado, y el resultado era un aclarado uniforme sin cristal ([ADR-0013](adr/0013-fondo-mica-opcional.md)).

### 4.5 Componentes

| Componente | Especificación |
| :--- | :--- |
| `SearchField` | 36 px de alto, ancho máximo 620 px, icono, placeholder, `Esc` limpia, `Ctrl+K` abre la paleta |
| `DocumentCard` | Portada 3:4, título 2 líneas, autor 1 línea, chips de estado, hover eleva 1 px |
| `DocumentRow` | Miniatura 40×52, título, ruta abreviada, etiquetas, estado |
| `TagChip` | Punto de color 8 px + nombre; clic filtra, `×` quita |
| `StatusBadge` | Punto + texto: listo, extrayendo, fallido, faltante, sin texto |
| `ProgressBar` | 4 px, acento, indeterminada para trabajos sin total |
| `Toast` | Abajo-derecha, 5 s, acción opcional, máx. 3 apilados |
| `CommandPalette` | 590 px, filtro en vivo, secciones y atajos a la derecha, `↑`/`↓` y `Enter` |
| `EmptyState` | Icono lineal, título, una frase, acción primaria |
| `ContextMenu` | Abrir, detalles, favorito, copiar ruta, mostrar en el Explorador, añadir etiqueta, quitar del catálogo |
| `Skeleton` | Bloque `bg.subtle` con pulso de 1.2 s (sin pulso si movimiento reducido) |

## 5. Flujos

### 5.1 Primera ejecución

1. Ventana de 720×520 con marca, una frase y botón **Elegir carpetas**.
2. Selector nativo de carpeta; se pueden añadir varias.
3. Resumen: "Se han encontrado 4 231 PDFs. Se indexarán en segundo plano."
4. La app entra a la biblioteca con barra de progreso; se puede usar mientras indexa.
5. Si no hay PDFs: estado vacío con "Arrastra archivos aquí" y explicación.

### 5.2 Importar

| Paso | UI |
| :--- | :--- |
| Arrastre sobre la ventana | Overlay de 2 px de acento con "Suelta para importar" |
| Validación | Los no-PDF se ignoran con un toast agregado |
| Descubrimiento | Barra de estado "Descubriendo…" |
| Encolado | "12 en cola · 480 por indexar" |
| Duplicado | Toast "3 archivos ya estaban en la biblioteca" |
| Error | Toast con "Ver detalles" que abre el panel de fallidos |

### 5.3 Buscar

1. `/` o clic en el campo abre la búsqueda; `Ctrl+K` abre la paleta de comandos (incluye «Buscar en la biblioteca»).
2. Debounce de 120 ms; se muestra un skeleton solo si la consulta tarda > 150 ms.
3. Resultados con snippet y términos resaltados.
4. Chips de filtros activos bajo el campo; `×` los quita.
5. Sin resultados: "No hay coincidencias para «x»" + sugerencias (quitar filtros, revisar fallidos, reconstruir índice).
6. `↑`/`↓` mueven la selección; `Enter` abre; `Espacio` previsualiza.

### 5.4 Leer

1. La tarjeta se expande con transición de 120 ms (sin animación si movimiento reducido).
2. Render rápido de la página; a los 160 ms se sustituye por la pasada nítida.
3. La barra se oculta al hacer scroll; reaparece al acercar el ratón arriba.
4. Al salir, se guarda página, desplazamiento y zoom.
5. `Alt+←` vuelve a la biblioteca conservando scroll y búsqueda.

### 5.5 Organizar

1. Selección con clic; `Ctrl+clic` multiselección; `Shift+clic` rango.
2. `F2` renombra el título; `Ctrl+Shift+F` alterna favorito.
3. Panel de etiquetas: escribir para filtrar, `Enter` crea si no existe.
4. Las etiquetas se aplican al instante (optimista) y se confirman con el evento del servicio.

## 6. Atajos de teclado

| Atajo | Acción |
| :--- | :--- |
| `Ctrl+K` | Paleta de comandos |
| `Ctrl+O` | Importar documentos |
| `Ctrl+,` | Ajustes |
| `Ctrl+F` | Buscar en el documento o en la biblioteca |
| `Ctrl+C` | Copiar el texto seleccionado (lector) |
| `Ctrl+A` | Seleccionar todo el documento (lector) |
| `Ctrl+Tab` | Pestaña siguiente (lector) |
| `Ctrl+W` | Cerrar la pestaña activa (lector) |
| `/` | Ir a la búsqueda |
| `F1` | Ayuda de atajos |
| `F5` | Reconciliar biblioteca |
| `Ctrl+1` / `Ctrl+2` | Vista de cuadrícula / lista |
| `Enter` | Abrir seleccionado o ejecutar comando |
| `Espacio` | Ver detalles |
| `↑` / `↓` | Navegar documentos, resultados o paleta |
| `←` / `→` | Página anterior / siguiente (lector) |
| `I` | Índice del documento (lector) |
| `Ctrl++` / `Ctrl+-` / `Ctrl+0` | Zoom |
| `Alt+←` | Volver |
| `Esc` | Cerrar capa, panel o volver |
| `F2` | Renombrar título |
| `Ctrl+Shift+F` | Favorito |
| `Supr` | Quitar del catálogo (confirmación; no borra el archivo) |

El índice del lector usa `I`, no `Tab`: `Tab` debe seguir moviendo el foco entre controles. Esta decisión corrige la propuesta inicial y ya está implementada en el prototipo.

## 7. Accesibilidad

- **Contraste:** todos los pares texto/fondo ≥ 4.5:1; texto grande ≥ 3:1. El tema claro y el oscuro se validan con una tabla de contraste en CI (script sobre tokens).
- **Foco:** anillo de 2 px `focus`, visible en todo control; orden de tabulación lógico; sin trampas de foco.
- **Teclado:** el 100 % de las acciones es alcanzable sin ratón; la paleta expone acciones sin atajo.
- **Tamaño de objetivo:** mínimo 32×32 px (28 px en modo compacto con separación).
- **Lector de pantalla:** AccessKit en egui; etiquetas en iconos, roles correctos y anuncios de progreso con `aria-live` equivalente.
- **Escalado:** 100–200 % sin recortes; la retícula reorganiza columnas.
- **Movimiento reducido:** desactiva sombras animadas, pulsos y transiciones de vista.
- **Alto contraste:** variante de tokens con bordes y texto reforzados.

## 8. Internacionalización

- Motor: `fluent-bundle` con recursos `es` y `en`; claves semánticas (`library.empty.title`), nunca texto concatenado.
- Fechas y números con `time`/`icu` según configuración regional de Windows.
- Plurales y género en el recurso, no en el código.
- Las rutas y nombres de archivo no se traducen ni se truncan sin elipsis.
- Diseño tolerante a +30 % de longitud de texto (alemán/francés futuro).

## 9. Estados y mensajes

| Estado | Comportamiento |
| :--- | :--- |
| **Vacío (sin biblioteca)** | Onboarding con acción principal |
| **Vacío (sin resultados)** | Explicación + sugerencias accionables |
| **Cargando** | Skeleton tras 150 ms; nunca spinner indefinido sin texto |
| **Indexando** | Barra de estado + progreso; la UI sigue usable |
| **Degradado** | Banner: "El índice se está reconstruyendo; la búsqueda puede estar incompleta" |
| **Error de documento** | Badge rojo y panel de detalles con causa y reintento |
| **Sin texto** | Badge ámbar "Sin texto reconocible" y explicación de OCR futuro |
| **Sin permisos** | Mensaje específico con ruta y acción "Elegir otra carpeta" |

Tono: directo, sin culpar al usuario, sin signos de exclamación. Ejemplo: "No se pudo abrir el archivo. Puede estar dañado o protegido." / "Reintentar" / "Ver detalles".

## 10. Rendimiento percibido

- Virtualización estricta de la retícula y de la lista de resultados (solo se pintan las filas visibles ±2).
- Miniaturas con `placeholder` de relación 3:4 para evitar saltos de layout.
- Precarga de miniaturas de la ventana siguiente durante el scroll inactivo.
- Búsqueda con debounce y cancelación lógica por `request_id`.
- Acciones optimistas (favorito, etiqueta) con reconciliación por evento.
- Nunca se bloquea el frame: si un dato falta, se pinta el estado de carga correspondiente.

## 11. Criterios de aceptación de UI

- [ ] La biblioteca con 50 000 documentos hace scroll a 60 fps.
- [ ] Toda acción de la tabla de atajos funciona y está documentada en `F1`.
- [ ] Los pares de color cumplen AA en ambos temas.
- [ ] La app es operable solo con teclado en los flujos UC-01 a UC-05.
- [ ] Los estados vacío, carga, error y degradado tienen diseño y texto.
- [ ] Español e inglés cubren el 100 % de cadenas visibles.
- [ ] Con escalado 200 % no hay controles cortados.

> **Estado de validación (0.2).** En el prototipo se verificaron sin errores de consola las seis rutas, los filtros por estado y etiqueta, el panel de detalles y la selección múltiple, la búsqueda por ámbitos, el lector (página, índice con `I`, búsqueda interna, zoom, tema de hoja, inmersivo), los tres pasos del onboarding con cifras dinámicas, las seis secciones de ajustes, la paleta con filtro en vivo y los diálogos. No hay desbordamiento horizontal a 1440, 1280, 1024, 760, 600 y 480 px. La lista completa de criterios vive en [vistas](diseno/vistas.md#14-criterios-de-aceptación-de-las-vistas) y el contraste medido en el [estudio de apariencia](diseno/estudio-apariencia.md#46-contraste-medido).
