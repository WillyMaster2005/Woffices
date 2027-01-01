# Prototipo navegable — Woffices Docs

**Versión:** 0.2
**Fecha:** 2026-12-06
**Naturaleza:** artefacto de diseño (contrato visual v0.2), no código de producción
**Documentos relacionados:** [Estudio de apariencia](../estudio-apariencia.md) · [Vistas](../vistas.md) · [UI/UX](../../04-ui-ux.md)

> **Nota (`v0.18.0`):** La maqueta refleja el estado inicial v0.2 (`2026-12-06`). Para las funcionalidades y atajos añadidos hasta `v0.18.0`, consulta [04 — UI/UX](../../04-ui-ux.md) y la [Guía de usuario](../../guia-usuario.md).

## 1. Qué es y qué no es

Este prototipo es una **maqueta interactiva de alta fidelidad** para revisar la apariencia, la jerarquía, los flujos y los estados de Woffices Docs antes de implementar la interfaz en Rust/egui.

**Es:**

- Un documento de diseño ejecutable: HTML, CSS y JavaScript sin dependencias.
- Una representación fiel de tokens, tipografía, portadas, lector y estados.
- Una herramienta para discutir decisiones concretas: contraste, densidad, textos, orden de acciones.

**No es:**

- Código de producción ni una base para copiar a `src/`.
- Un lector de PDF real: las páginas del lector son facsímiles tipográficos.
- Un backend: no hay red, base de datos, archivos ni telemetría.
- Una prueba de rendimiento: el navegador no representa el render de PDFium.

La aplicación final será nativa, con egui. Este prototipo sirve para **decidir** y luego **trasladar tokens y estructura**, no para reutilizar su implementación web.

## 2. Cómo abrirlo

No necesita instalación ni compilación. Cualquier servidor estático sirve.

### Opción A — servidor PHP de XAMPP (usada en la revisión)

```powershell
C:\xampp_lite_8_5\apps\php\php.exe -S 127.0.0.1:8123 -t C:\xampp_lite_8_5\www\Woffices
```

Abrir:

```text
http://127.0.0.1:8123/docs/woffices-docs/diseno/prototipo/index.html
```

### Opción B — Python

```powershell
python -m http.server 8123 --directory C:\xampp_lite_8_5\www\Woffices
```

### Opción C — abrir el archivo

Doble clic en `index.html` también funciona en un navegador moderno. El portapapeles puede requerir un origen HTTP; el resto de la navegación y el estado local funcionan igual.

Requisitos: navegador Chromium, Firefox o Edge actualizado. Sin conexión a internet.

## 3. Estructura

| Archivo | Contenido | Líneas aprox. |
| :--- | :--- | ---: |
| `index.html` | Shell semántico, puntos de montaje y carga de scripts | 38 |
| `app.css` | Tokens, componentes, vistas, responsive y movimiento reducido | 1.920 |
| `data.js` | 20 documentos de demostración, tintes, tipos, textos del lector | 560 |
| `app.js` | Estado, rutas, render, eventos, acciones y persistencia | 2.700 |

No hay imágenes, fuentes ni scripts externos. Los iconos son SVG en línea y las portadas se construyen con HTML/CSS.

## 4. Rutas

| Hash | Vista |
| :--- | :--- |
| `#biblioteca` | Biblioteca (por defecto) |
| `#buscar` | Búsqueda |
| `#lector` | Lector del último documento abierto (o `d01`) |
| `#onboarding` | Primeros pasos |
| `#ajustes` | Ajustes |
| `#kit` | Kit de interfaz |

Las rutas son enlaces reales: se puede compartir una vista concreta y usar atrás/adelante.

## 5. Recorrido de revisión sugerido

1. **Biblioteca.** Abrir en `#biblioteca`; comprobar la retícula, el orden y el cambio a lista (`Ctrl 2`).
2. **Aviso de atención.** En «Todas», revisar el banner de fallidos/faltantes y entrar en «Archivos faltantes».
3. **Detalles.** Abrir un documento; revisar metadatos, ruta, etiquetas y acciones. Probar `Espacio` sobre una tarjeta enfocada.
4. **Lote.** `Ctrl` + clic en dos tarjetas; revisar la pila, el recuento y las acciones de selección.
5. **Búsqueda.** Escribir «informe»; cambiar de ámbito; recorrer resultados y abrir uno.
6. **Lector.** Abrir «Informe anual 2025»; probar página anterior/siguiente, entrada directa, `I`, `Ctrl F`, zoom y tema de hoja.
7. **Onboarding.** En `#onboarding`, elegir carpetas, escanear, esperar el 100 % y ver el resumen.
8. **Ajustes.** Recorrer las seis secciones; cambiar a tema claro y densidad compacta; volver al tema oscuro.
9. **Paleta.** `Ctrl K`, escribir «ajustes», `Enter`; repetir con «tema» y «leer».
10. **Responsive.** Reducir la ventana y comprobar el raíl, el cajón, el lector y el onboarding.
11. **Kit.** En `#kit`, revisar tokens, contraste, tipografía, portadas, controles y estados.

## 6. Datos de demostración

- 20 documentos en memoria: 19 únicos y 1 copia agrupada.
- 1 540 páginas y ~165,8 MB referenciados.
- 4 favoritos, 11 sin leer, 1 indexando, 1 fallido, 1 faltante, 1 sin texto.
- Etiquetas con color estable: informes, legales, facturas, apuntes, estudios, guías, etc.
- Tipos documentales: informe, contrato, manual, académico, factura, novela, guía, recetario, catálogo y plano.
- Textos de lector específicos por tipo; no se reutiliza el mismo párrafo en todos.

Los nombres, rutas y cifras son ficticios. Ningún dato corresponde a archivos reales del equipo.

## 7. Interacciones implementadas

| Área | Comportamiento |
| :--- | :--- |
| Navegación | Rutas por hash, sidebar, cajón, atrás/adelante |
| Biblioteca | Cuadrícula/lista, orden, filtros, etiquetas, copias, selección múltiple |
| Tarjetas | Clic en detalles, `Enter` abre, `Espacio` detalles, menú contextual |
| Detalles | Metadatos, ruta, copiar, etiquetas, favorito, acciones de estado |
| Búsqueda | Consulta, ámbitos, resaltado, selección, previsualización, sugerencias |
| Lector | Página, entrada directa, zoom, índice, búsqueda interna, temas, inmersivo |
| Onboarding | Selección de carpetas, simulación de escaneo, resumen dinámico |
| Ajustes | Secciones, tema, densidad, movimiento, toggles y selects |
| Capas | Paleta, menú, modales, velo, avisos |
| Persistencia | Tema, densidad, movimiento, tema de hoja y flags en `localStorage` |

Acciones **simuladas** con aviso, sin efecto real: importar, reconciliar, reintentar, localizar, abrir carpeta, abrir externo, copiar ruta, reindexar, OCR, restablecer, quitar del catálogo y operaciones en lote.

## 8. Atajos

| Atajo | Acción |
| :--- | :--- |
| `Ctrl K` | Paleta de comandos |
| `Ctrl O` | Importar |
| `Ctrl ,` | Ajustes |
| `Ctrl F` | Buscar en el documento o en la biblioteca |
| `/` | Ir a la búsqueda |
| `F1` | Ayuda de atajos |
| `F5` | Reconciliar |
| `Ctrl 1` / `Ctrl 2` | Cuadrícula / lista |
| `↑` `↓` | Navegar resultados o paleta |
| `Enter` | Abrir o ejecutar |
| `Espacio` | Ver detalles |
| `←` `→` | Página anterior / siguiente |
| `I` | Índice del lector |
| `Ctrl +` / `Ctrl −` / `Ctrl 0` | Zoom |
| `Esc` | Cerrar capa, panel o volver |

El índice del lector usa `I`, no `Tab`: `Tab` debe seguir moviendo el foco entre controles. Esta decisión corrige la propuesta inicial de `04-ui-ux.md` y ya está reflejada en el prototipo.

## 9. Persistencia

Claves en `localStorage`, con prefijo `woffices.`:

| Clave | Valores |
| :--- | :--- |
| `theme` | `dark`, `light`, `system` |
| `density` | `comoda`, `compacta` |
| `reduceMotion` | booleano |
| `readerTheme` | `claro`, `sepia`, `oscuro` |
| `flags` | subcarpetas, vigilar, continuo, recordar, ajustar al ancho, indexar al iniciar |

El resto del estado (filtro, selección, consulta, página, zoom) vive en memoria y se reinicia al recargar. Esto es deliberado: el prototipo no simula una base de datos.

## 10. Relación con la aplicación real

| Prototipo | Producción (egui) |
| :--- | :--- |
| Variables CSS | `Theme` con `Color32` y `Rounding` |
| Portada facsímil | Miniatura real de la página 1 cacheada; facsímil como fallback |
| Hoja HTML | Render de PDFium con caché acotada y generaciones |
| `location.hash` | Router de vista en memoria con historial propio |
| `localStorage` | `config.toml` + `redb` (`catalog.redb`, ADR-0011) |
| Búsqueda simulada | Tantivy sobre texto extraído |
| Avisos simulados | Eventos del servicio y trabajos reales |
| Iconos SVG | Iconos vectoriales propios embebidos en egui |
| Responsive CSS | Cálculo de columnas y paneles por ancho de ventana |
| `prefers-reduced-motion` | Ajuste de configuración y animaciones de egui |

Lo que **sí** se traslada sin cambios: nombres y valores de tokens, jerarquía tipográfica, medidas de componentes, textos, orden de acciones, estados y reglas de accesibilidad.

Lo que **no** se traslada: HTML, CSS, JavaScript, facsímiles y la simulación de trabajos.

## 11. Limitaciones conocidas

- No lee PDFs ni archivos del disco.
- No hay importación, reconciliación ni indexación reales.
- Las páginas del lector son composiciones tipográficas, no el contenido del documento.
- La búsqueda trabaja sobre textos de demostración, no sobre un índice full-text.
- El zoom del lector escala la hoja facsímil; no representa la calidad de render de PDFium.
- El portapapeles puede fallar fuera de un origen HTTP.
- No se han tomado capturas automatizadas en esta revisión; la validación se hizo por DOM, medidas y consola.

## 12. Criterios de revisión

- [x] Sin errores de consola en las seis rutas.
- [x] Sin desbordamiento horizontal a 1440, 1280, 1024, 760, 600 y 480 px.
- [x] Tokens y contrastes coherentes con el estudio de apariencia.
- [x] Ninguna imagen, fuente o petición de red.
- [x] Todos los estados vacíos, de error y de progreso tienen texto.
- [x] La navegación por teclado cubre los flujos principales.
- [ ] Aprobación visual del usuario.
- [ ] Congelar tokens para M1 y trasladarlos a `src/theme.rs`.

## 13. Mantenimiento

- Los tokens viven en un único bloque `:root` de `app.css`; no se duplican valores en componentes.
- Los textos de interfaz están en español y preparados para extraerse a recursos `es`/`en`.
- Los datos de demostración están separados en `data.js`; no se mezclan con la lógica.
- Cualquier cambio visual debe actualizar, si procede, el [estudio de apariencia](../estudio-apariencia.md), las [vistas](../vistas.md) y la tabla de contraste del kit.
- El prototipo no debe crecer hacia funcionalidad de producción: si una interacción necesita backend, se simula y se documenta.
