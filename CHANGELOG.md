# Changelog

Todos los cambios notables de **Woffices Docs** se documentan en este archivo.
El formato sigue [Keep a Changelog](https://keepachangelog.com/es-ES/1.1.0/) y el
versionado sigue [SemVer](https://semver.org/lang/es/). La fuente única de
verdad de la versión vive en `[workspace.package].version` dentro de `Cargo.toml`.

## [0.8.1] - 2026-12-25

> **Nota (WIP):** La edición de PDF continúa **en desarrollo** y el resultado puede variar o fallar en algunos documentos complejos. Por defecto usa **Guardar copia…** antes de reemplazar el archivo original.

### Añadido
- lectura de notas adhesivas guardadas (`/Annot /Text`) desde PDFium con ventana emergente, copia y cierre (`8059228`)
- extraer rango de páginas y unir varios PDFs desde `woffices-pdf-edit` y la paleta de comandos (`8059228`)
- notificaciones nativas de Windows para PDFs nuevos detectados (`[ingest].notify_new_pdfs`) con botón **Probar** en **Ajustes → Biblioteca** (`8059228`)
- identidad `AUMID` propia (`Woffices.Docs`), icono en el toast y protocolo `woffices-docs://` con botón **Abrir archivo** / **Abrir biblioteca** en el instalador MSI (`2c6dd0c`)

### Corregido
- compatibilidad con Windows PowerShell 5.1 al enviar toasts WinRT eliminando `Register-ObjectEvent` (`INVALID_REGISTRATION`) y cobertura para detecciones del vigilante de carpetas (`8059228`)

## [0.8.0] - 2026-12-25

> **Aviso importante (WIP):** La edición de PDF está **en desarrollo** y el resultado puede variar o fallar en algunos documentos (especialmente PDFs complejos, fuentes `Type3`/`Type0` o subconjuntos con glifos faltantes). Por defecto usa **Guardar copia…** y revisa el archivo resultante antes de sustituir el original.

### Añadido
- pulir edición WIP, resaltador interactivo, agrupación por párrafos, vista previa y diálogo de cierre seguro (`8274f83`)
- editor por bloques, anotaciones PDF (`/Highlight`, `/Text`), operaciones de página y respaldo `.bak` (`dd31f8e`)
- completar fase 3 con vista previa en vivo de PDFium (`38d775c`)
- completar fase 2 con codificación, `TJ`, `Form XObjects` y fix de trailer (`cc101c3`)
- completar fase 1 con editor en línea, estilos e imágenes PNG (`617c338`)
- completar fase 0 con barra de edición, vista limpia e i18n (`7bb90e9`)

### Rendimiento y refactor
- vista previa de 1 página, refactor de `app` y fix de fuentes subset (`bac14ec`)

## [0.7.1] - 2026-12-25

### Corregido
- corregir glifo de búsqueda, traducir tooltips, añadir Ctrl+A y menú en resultados (`c3cf8be`)

## [0.7.0] - 2026-12-25

### Añadido
- mostrar hash BLAKE3 copiable y pulir traducciones es/en (`85bfb78`)
- añadir acciones masivas y gestión de etiquetas (`75775fd`)
- añadir árbol de carpetas importadas estilo explorador (`a4a2f46`)
- completar traducción en atajos, primeros pasos y resúmenes (`18a7fd1`)
- añadir soporte español/inglés en vivo y corregir ID duplicado (`2ab2170`)
- pausar y reanudar la ingesta en segundo plano (`427c9d6`)

### Rendimiento y refactor
- optimizar inserciones por lote y extractos de 100 KB (`887ccc1`)

### Documentación y mantenimiento
- test(testkit): añadir fixtures deterministas, integración y benchmarks (`4d068fc`)

## [0.6.0] - 2026-12-25

### Añadido
- añadir respaldo portable JSON con confirmación visual (`0a1d233`)
- añadir estado leído y no leído persistente (`cf1bd61`)

### Corregido
- aplicar filtros estructurados en consultas sin texto y mixtas (`2a3ce61`)

## [0.5.0] - 2026-12-25

### Añadido
- exportar la página actual como imagen PNG (`106ce5c`)
- añadir búsquedas guardadas y editor de exclusiones (`2e51e71`)
- unificar filtro de biblioteca con búsqueda profunda y atajos (`d0e4a98`)
- aplicar filtros exclude y añadir historial de búsquedas (`95afc9d`)
- editar metadatos, abrir con otra app y reintentar fallidos (`7984dba`)
- añadir vigilancia de carpetas en tiempo real con debounce (`f9e325f`)
- conectar densidad, vista inicial y tema Sistema al enfocar (`7ade9bf`)

### Corregido
- recortar regiones en puntos PDF sin escalar (`18b0612`)

## [0.4.3] - 2026-12-25

### Añadido
- activar selector Sistema/Oscuro/Claro y endurecer diseño responsive (`d157f3f`)
- añadir presets de acento editorial con Tinta por defecto (`9fdc1d4`)

### Corregido
- adaptar sombreado de Tinta al color de la hoja (`c2b2566`)

## [0.4.2] - 2026-12-24

### Corregido
- mantener tamaño compacto y orden del selector Cuadrícula/Lista (`ba56165`)

### Documentación y mantenimiento
- docs(changelog): marcar v0.4.1 como cancelada (`7cd3104`)

## [0.4.1] - 2026-12-24 (cancelada)

> Versión cancelada antes de su publicación por una regresión crítica en la cabecera de la biblioteca (selector `Cuadrícula | Lista` estirado), corregida en `0.4.2`.

### Añadido
- impedir segunda instancia y reenviar PDFs a la ventana activa (`bfd5e01`)

### Corregido
- corregir orden invertido del selector Cuadrícula/Lista (`36c6a2e`)

## [0.4.0] - 2026-12-24

### Añadido
- Edición por capas, redacción y tipos de edición en `woffices-pdf-edit` (`36f9a5b`).
- Integración de edición en el lector, asociación opt-in de `.pdf` con Windows y motor de scroll fluido (`9a7fb4d`).
- Instaladores por usuario MSI (WiX) e Inno Setup con icono dedicado `.pdf` (`350404f`).
- Panel de índice flotante redondeado, menú contextual en pestañas (`Cerrar`, `Cerrar otras`, `Mostrar en el Explorador`) y alineación del menú `+` (`511e893`).
- Paneles flotantes unificados en Biblioteca, Búsqueda y Ajustes, cabecera alineada (`34 px` / `24 px`), desplegable de orden propio, controles `segmented`/`toggle` animado/`Slider`, confirmación destructiva de estadísticas y fila `Copiar ruta` con aviso temporal (`eb93fca`, `2d7f979`).

### Interfaz y estilo
- Escala armónica de radios (`4 / 8 / 10 / 14 / 18 / 999 px`), barras de desplazamiento flotantes delgadas y recorte redondeado de portadas (`44adccf`).
- Paleta oscura obsidiana calibrada cercana al negro, primitivos compartidos en `theme.rs` y pruebas de contraste WCAG ampliadas en claro y oscuro (`1cbc81c`).

### Corregido
- Eliminadas las líneas horizontales entre franjas del PDF causadas por *feathering* de `RectShape` (`7b6ccaa`).
- Corregido el incrustado de icono y metadatos en `windows-gnu` usando `rc.exe` + `cvtres.exe` sin avisos de compilación (`a11c23d`).
- Añadidos estados de carga y error en el lector y retirada la sala vacía sin uso (`187c305`).
- Evitado el descarte de `RenderResponse::Opened` por cambio HiDPI al abrir un PDF directamente desde CLI o Explorador (`30bdc97`).

### Documentación
- Actualización de documentación y registro de decisiones ADR 0014–0018 (`adc1fbc`).

## [0.3.0]
Ver etiqueta [`v0.3.0`](https://github.com/WillyMaster2005/Woffices/releases/tag/v0.3.0).

## [0.2.0]
Ver etiqueta [`v0.2.0`](https://github.com/WillyMaster2005/Woffices/releases/tag/v0.2.0).

## [0.1.0]
Ver etiqueta [`v0.1.0`](https://github.com/WillyMaster2005/Woffices/releases/tag/v0.1.0).
