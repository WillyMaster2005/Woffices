# Vistas — Woffices Docs

**Versión:** 0.2
**Fecha:** 2026-12-06
**Estado:** especificación de las vistas implementadas en el prototipo v0.2
**Referencias:** [Estudio de apariencia](estudio-apariencia.md) · [Prototipo](prototipo/index.html) · [UI/UX](../04-ui-ux.md)

> **Nota (`v0.18.0`):** Este archivo documenta el contrato visual del prototipo v0.2 (`2026-12-06`). Para la barra de título sin marco, paneles planos Opción B, tema *Noche cálida*, modo libro, *Quick Look*, vista dividida y atajos vigentes, consulta [04 — UI/UX](../04-ui-ux.md) y la [Guía de usuario](../guia-usuario.md).

## 1. Mapa de rutas

| Ruta | Vista | Propósito |
| :--- | :--- | :--- |
| `#biblioteca` | Biblioteca | Explorar, filtrar, ordenar y abrir documentos |
| `#buscar` | Búsqueda | Búsqueda full-text con previsualización |
| `#lector` | Lector | Lectura continua de un PDF |
| `#onboarding` | Primeros pasos | Configurar carpetas e indexar |
| `#ajustes` | Ajustes | Apariencia, biblioteca, lector, índice, atajos, acerca |
| `#kit` | Kit de interfaz | Documentación viva de tokens y componentes |

La ruta se refleja en `location.hash`; atrás/adelante del navegador funciona. El título del documento cambia con la vista.

## 2. Shell

```text
┌────────────┬────────────────────────────────────────────────────────────┐
│            │  Buscar…                               Importar  ◐  ⌘  ?     │ 56 px
│  Sidebar   ├────────────────────────────────────────────────────────────┤
│  248 px    │                                                            │
│            │                        Vista                               │
│            │                                                            │
│            ├────────────────────────────────────────────────────────────┤
│            │  documentos · páginas · tamaño   estado   avisos   win-x64   │ 28 px
└────────────┴────────────────────────────────────────────────────────────┘
```

### 2.1 Barra lateral

- **Marca:** símbolo propio + «Woffices / Documentos».
- **Biblioteca:** Todas, Recientes, Favoritos, Sin leer. Cada elemento con contador.
- **Estado:** Indexando, No se pudieron leer, Archivos faltantes, Sin texto.
- **Etiquetas:** las 7 primeras con punto de tinte y contador; «Ver n» expande.
- **Pie:** tarjeta de índice (cola o «Índice al día»), herramientas (importar, reconciliar, ajustes, atajos) y versión.

Comportamiento:

- Ancho completo 248 px.
- Entre 1180 y 861 px se reduce a **raíl de 64 px** con solo iconos; cada icono conserva `title` y `aria-label`.
- Por debajo de 860 px se convierte en **cajón** de 248 px con velo; se abre con el botón de menú y se cierra con el velo, `Esc` o al elegir una sección.
- El elemento activo se marca con fondo, texto principal y una barra de acento de 2 px en el borde izquierdo.

### 2.2 Barra superior

- Campo de búsqueda con icono, placeholder con el número de documentos y pista `Ctrl K`.
- Al escribir, limpia el filtro y navega a `#buscar`.
- Botón **Importar** (primario), separador, tema, **Ajustes**, paleta de comandos y ayuda.
- Por debajo de 640 px el botón Importar queda solo con icono y se oculta la pista de teclado.

### 2.3 Barra de estado

- Izquierda: documentos, páginas y tamaño.
- Centro: «Índice al día · sin telemetría · datos locales» o progreso de indexación con barra.
- Derecha: avisos de fallidos/faltantes, «Windows · x64» y versión.
- En pantallas estrechas se ocultan páginas, tamaño y el centro; los avisos permanecen.

## 3. Biblioteca

### 3.1 Cabecera

| Elemento | Contenido |
| :--- | :--- |
| Eyebrow | «Tus documentos», «Biblioteca» o «Etiqueta» |
| Título | «Biblioteca», nombre del filtro o de la etiqueta |
| Subtítulo | Número de documentos y páginas; orden activo |
| Orden | Más recientes, Título A–Z, Más páginas, Fecha de alta, Tamaño |
| Vista | Cuadrícula / lista (`Ctrl 1` / `Ctrl 2`) |
| Acción | Importar |

### 3.2 Aviso de atención

Solo en «Todas» y si hay fallidos o faltantes. Explica cuántos documentos necesitan atención y ofrece «Revisar» / «Localizar». No es un modal: convive con la retícula.

### 3.3 Cuadrícula

- Columnas automáticas con mínimo 168 px (140 px por debajo de 640, dos columnas fijas por debajo de 420).
- Portada con proporción de papel, sombra suave y tinte estable.
- Título hasta dos líneas; autor y páginas en una línea; estado con punto y texto.
- Acciones: clic en la tarjeta abre detalles; `Enter` abre el lector; `Espacio` abre detalles; botón «Más» abre el menú contextual.
- Selección múltiple con `Ctrl`/`Shift` + clic; las tarjetas seleccionadas muestran borde de acento.
- Pie: «Mostrando n de m documentos» y control para mostrar u ocultar copias agrupadas.

### 3.4 Lista

- Miniatura 40 × 52, título, ruta completa, etiquetas, páginas y tamaño, estado y menú.
- Altura de fila 67 px en densidad cómoda.
- La ruta se trunca con elipsis y se puede copiar desde el menú o los detalles.

### 3.5 Estados

| Situación | Respuesta |
| :--- | :--- |
| Filtro sin documentos | Estado vacío específico con acción para volver o importar |
| Documento fallido | Tarjeta con icono de aviso y estado «No se pudo leer» |
| Archivo faltante | Tarjeta con aviso y acción «Localizar» en detalles |
| Indexando | Estado «Extrayendo texto · n %» y contador en la barra de estado |
| Copia duplicada | Oculta por defecto; el pie indica cuántas hay y permite mostrarlas |

## 4. Panel de detalles

Ancho 368 px (340 px entre 980 y 861; 380 px o 92 vw como capa por debajo de 860; pantalla completa por debajo de 640).

Contenido de un documento:

1. Portada, título y «autor · año».
2. Acción principal contextual: Abrir, Localizar archivo o Reintentar lectura.
3. Menú de acciones.
4. Metadatos: autor, tipo, páginas, tamaño, modificado, añadido, estado.
5. Ruta con botón de copiar.
6. Nota de estado si procede (fallo, faltante, sin texto, indexando, copia, progreso de lectura).
7. Etiquetas con quitado individual y añadir.
8. Acciones: mostrar en el Explorador, favorito, quitar de la biblioteca.

Selección múltiple:

- Pila de hasta tres portadas, «n documentos», páginas y tamaño totales.
- Abrir el primero, quitar selección, lista de títulos, añadir etiqueta a todos, favorito y quitar del catálogo.

El panel no atrapa el foco: es un `dialog` no modal con cierre por `Esc`, botón y velo.

## 5. Búsqueda

### 5.1 Estado inicial

- Título «Buscar en la biblioteca», explicación y sugerencias: presupuesto, contrato, memoria, factura 2025, aves, termodinámica.
- Tira de recientes con cuatro portadas.

### 5.2 Resultados

- Cabecera: consulta entre comillas, número de coincidencias y ámbito activo.
- Chips de ámbito: Todo, Título y autor, Contenido, Etiquetas.
- Lista de resultados: portada, título con términos resaltados, ruta, fragmento con contexto, etiquetas, estado y página estimada.
- Panel de previsualización a la derecha (oculto por debajo de 980 px): portada, título, autor, páginas, Abrir, Detalles, dos párrafos de contexto y metadatos.
- Navegación con `↑`/`↓`; `Enter` abre el resultado activo; el ratón selecciona.
- Sin resultados: explicación con la consulta y el ámbito, más acciones para ampliar o limpiar.

La búsqueda es local. El texto «Solo en este equipo» y la nota de privacidad lo recuerdan sin dramatismo.

## 6. Lector

### 6.1 Cromo

- Barra de 52 px: volver, título y ruta, navegación de página con entrada directa, píldora «Demo», índice, buscar, tema de hoja, zoom y modo inmersivo.
- Barra de progreso de 2 px en el borde superior.
- Píldora inferior con página actual y porcentaje.
- La ruta se oculta por debajo de 860 px; el título desaparece por debajo de 640.

### 6.2 Escenario

- Fondo de lectura más oscuro que el lienzo.
- Hojas de hasta 680 px de ancho, con marco, lomo tintado, sombra y proporción de papel.
- Se muestran la página actual y la siguiente para dar continuidad; el scroll es continuo.
- Nota de facsímil al final del escenario: en producción la página la renderiza PDFium.

### 6.3 Índice

- Panel de 280 px a la derecha; por debajo de 860 px se superpone a la hoja.
- Entradas: Portada, secciones del tipo documental, Desarrollo, Conclusiones, Anexos, con página.
- Se abre con el botón o con `I`; se cierra con el mismo atajo, el botón o `Esc`.

### 6.4 Buscar en el documento

- Barra bajo la barra del lector con campo, contador «n de m», anterior, siguiente y cerrar.
- `Ctrl F` abre y enfoca; `Enter` avanza; `Shift Enter` retrocede.
- Sin coincidencias: «Sin resultados», sin bloquear la lectura.

### 6.5 Tema de la hoja

- Menú emergente con Papel claro, Sepia y Hoja oscura, muestra de color y marca de selección.
- El cambio se guarda y se aplica al instante.
- El tema de hoja es independiente del tema de la interfaz.

### 6.6 Estados no disponibles

- **Archivo faltante:** explicación, Localizar archivo, Abrir con otra aplicación, Volver.
- **Documento fallido:** explicación, Reintentar, Abrir con otra aplicación, Volver.
- **Sin texto:** la hoja se muestra con una nota que advierte que la búsqueda no encontrará palabras.

## 7. Primeros pasos

Contenedor de hasta 1020 px, dos columnas 44/56, altura mínima 600 px. Por debajo de 860 px se apila y el contenedor hace scroll; el botón «Saltar introducción» queda fuera de la tarjeta.

- **Columna editorial:** marca, «Tu biblioteca documental, en calma», tres promesas (búsqueda local, lector continuo, privado por diseño) y pila de portadas.
- **Pasos:** Carpeta → Indexación → Listo.

| Paso | Contenido |
| :--- | :--- |
| 1. Carpetas | Cuatro carpetas sugeridas con ruta y número de PDF; selección múltiple; añadir carpeta; resumen de documentos y carpetas; nota de privacidad; «Configurar más tarde» y «Escanear n PDF» |
| 2. Indexación | Barra de progreso con porcentaje, cuatro tareas con estado, opción de omitir animación; «Ver resultados» se habilita al 100 % |
| 3. Listo | Marca de éxito, recuento de documentos y páginas, tamaño referenciado, nota de demostración, repetir recorrido y abrir la biblioteca |

El recuento final se calcula con las carpetas elegidas: no hay cifras fijas incoherentes.

## 8. Ajustes

Cabecera con título, descripción, Restablecer y volver a la biblioteca. Navegación lateral de seis secciones; por debajo de 860 px pasa a filas de chips.

| Sección | Contenido |
| :--- | :--- |
| **Apariencia** | Tema claro/oscuro/sistema, densidad cómoda/compacta, reducir movimiento, tema de hoja, zoom inicial |
| **Biblioteca** | Raíces con ruta y recuento, añadir/quitar, reconciliar, subcarpetas, vigilar cambios, agrupar copias, exclusiones |
| **Lector** | Desplazamiento continuo, recordar posición, ajustar al ancho, tema de hoja, barra inmersiva, recordatorio de atajos |
| **Índice** | Estado con anillo de progreso, páginas procesadas, última pasada, tamaño, versión, reconstruir, abrir carpeta, indexar al iniciar, OCR (no MVP), limpiar al salir |
| **Atajos** | Tabla por grupos: General, Biblioteca, Lector |
| **Acerca de** | Versión, modelo gratuito y local-first, plataforma win-x64, tecnología, licencia, código, kit, atajos, diagnóstico |

Cada fila tiene etiqueta, explicación y control a la derecha; en pantallas estrechas se apila. Los controles simulados responden con un aviso claro de que el prototipo no ejecuta la acción real.

## 9. Kit de interfaz

Documentación viva dentro del producto:

1. **Color:** muestras de tokens y tabla de contraste calculado.
2. **Tipografía:** especímenes de display, título, cuerpo, caption y mono.
3. **Portadas:** una muestra de cada plantilla documental.
4. **Controles:** botones, insignias, etiquetas, switches, segmentados, progreso y teclas.
5. **Iconografía:** rejilla de iconos con su nombre.
6. **Estados:** vacío, esqueleto y notas de estado.
7. **Movimiento:** duraciones, curvas y reglas.

El kit permite revisar el sistema sin abrir el CSS y sirve de contrato entre diseño e implementación.

## 10. Capas superiores

| Capa | Especificación |
| :--- | :--- |
| **Paleta de comandos** | `Ctrl K`; campo con filtro, hasta 14 comandos, teclas a la derecha, `↑`/`↓`, `Enter`, `Esc`; fondo con velo |
| **Menú contextual** | Abrir, detalles, favorito, copiar ruta, mostrar en el Explorador, añadir etiqueta, quitar; se posiciona junto al botón y se ajusta al viewport |
| **Atajos (F1)** | Modal ancho con tabla por grupos y botón Entendido |
| **Importar (Ctrl O)** | Modal con explicación, campo de ruta y acciones Cancelar / Elegir carpeta |
| **Avisos** | Abajo a la derecha, máx. 3, 5,2 s, icono por tono, acción opcional y cierre |
| **Velo de navegación** | Solo en modo cajón; cierra al pulsar |

Los modales cierran con `Esc`, con el botón y con clic en el velo; el foco se mueve al primer control útil.

## 11. Estados transversales

| Estado | Tratamiento |
| :--- | :--- |
| Vacío | Icono lineal, título, una frase y acción |
| Carga | Esqueleto con la forma final; sin spinner sin texto |
| Error | Color peligro + icono + explicación + reintento |
| Progreso | Barra determinada con porcentaje; indeterminada solo si no hay total |
| Selección | Borde y fondo de acento, contador en detalles |
| Deshabilitado | Opacidad reducida, sin hover, `disabled` real |
| Enfoque | Anillo de 2 px, offset 2 px, visible sobre cualquier superficie |

## 12. Responsive

| Ancho | Cambios |
| :--- | :--- |
| ≥ 1181 px | Sidebar 248 px, detalles 368 px, búsqueda con previsualización |
| 1180–981 px | Sidebar en raíl de 64 px; detalles 340 px |
| 980–861 px | Búsqueda sin panel de previsualización; kit y estados a una columna |
| 860–641 px | Sidebar en cajón; onboarding apilado; detalles en capa de 380 px / 92 vw; lector con índice superpuesto |
| 640–421 px | Detalles a pantalla completa; topbar compacta; una columna en ajustes; tipografía de hoja reducida |
| ≤ 420 px | Cuadrícula fija de dos columnas; selector de orden más estrecho |

Validado sin desbordamiento horizontal en 1440, 1280, 1024, 760, 600 y 480 px.

## 13. Teclado y foco

| Atajo | Acción |
| :--- | :--- |
| `Ctrl K` | Paleta de comandos |
| `Ctrl O` | Importar |
| `Ctrl ,` | Ajustes |
| `Ctrl F` | Buscar en el documento o en la biblioteca |
| `/` | Ir a la búsqueda |
| `F1` | Atajos |
| `F5` | Reconciliar |
| `Ctrl 1` / `Ctrl 2` | Cuadrícula / lista |
| `↑` `↓` | Navegar resultados o paleta |
| `Enter` | Abrir documento o ejecutar comando |
| `Espacio` | Ver detalles |
| `←` `→` | Página anterior / siguiente |
| `I` | Índice del lector |
| `Ctrl +` / `Ctrl −` / `Ctrl 0` | Zoom |
| `Esc` | Cerrar capa, panel o volver |

El foco nunca queda atrapado. Al cerrar una capa vuelve al control que la abrió. Los atajos de tarjeta funcionan sobre el elemento enfocado, no sobre el ratón.

## 14. Criterios de aceptación de las vistas

- [x] Las seis rutas cargan sin errores de consola y actualizan el título.
- [x] La biblioteca muestra los 19 documentos únicos y permite cambiar entre cuadrícula y lista.
- [x] Los filtros por estado y etiqueta muestran el subconjunto correcto.
- [x] El panel de detalles abre con siete filas de metadatos y acciones contextuales.
- [x] La selección múltiple muestra el panel de lote.
- [x] La búsqueda filtra por ámbito y resalta términos.
- [x] El lector navega, cambia de tema, abre índice y busca dentro del documento.
- [x] El onboarding completa los tres pasos y calcula las cifras con las carpetas elegidas.
- [x] Las seis secciones de ajustes renderizan y los toggles responden.
- [x] La paleta filtra, navega con flechas y ejecuta con `Enter`.
- [x] Los diálogos y avisos se abren y cierran con ratón y teclado.
- [x] No hay desbordamiento horizontal en los anchos probados.
- [ ] Revisión visual final del usuario.
