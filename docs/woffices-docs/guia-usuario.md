# Guía de usuario — Woffices Docs

Woffices Docs es una biblioteca y lector documental **local-first** para Windows
10/11 (64 bits). Funciona sin cuenta, sin nube, sin telemetría y sin conexión a
internet.

---

## 1. Primeros pasos

1. **Instalación:**
   - **Instalador MSI (`WofficesDocs-<ver>-x64.msi`):** instala por usuario (sin
     privilegios de administrador) en `%LOCALAPPDATA%\Programs\Woffices Docs\`,
     crea acceso directo, registra la identidad de notificaciones y permite
     activar «Abrir con Woffices Docs» para `.pdf` sin tocar tu lector
     predeterminado.
   - **ZIP portable (`WofficesDocs-<ver>-x64.zip`):** descomprime y ejecuta
     `woffices.exe` directamente.
2. **Importar carpetas:** en el recorrido inicial, desde **Ajustes → Biblioteca**
   o arrastrando carpetas/PDFs a la ventana. Woffices **no mueve ni copia** tus
   PDFs: los referencia en su ruta original.
3. **Buscar y organizar:** usa la barra de búsqueda (por título, autor o
   contenido indexado), **Listas de lectura**, etiquetas con `+`, resolución de
   duplicados `BLAKE3` o pulsa `Ctrl + K` para abrir la paleta de comandos.
4. **Vista rápida y sesiones:** en **Biblioteca**, pulsa `Espacio` sobre un
   PDF para abrir **Quick Look** (precarga `página + 1` y salto `Pág. N`). En la
   barra superior puedes **fijar pestañas**, guardar **sesiones de estudio**,
   reordenarlas por arrastre o reabrir cerradas con `Ctrl + Shift + T`.
5. **Lectura avanzada y enlaces:** usa **Modo libro (`B`)** (portada suelta `C`,
   ajuste `F`), **Vista dividida (`Ctrl + \`)**, **Modo presentación (`F5`)**,
   **Rotación temporal (`Ctrl + Shift + R`)** y el botón para copiar enlaces
   profundos `woffices-docs://` a documento y página (o desde notas/citas).
6. **OCR local opcional:** desde **Detalles → Reconocer texto (OCR)** o
   **Ajustes → Índice** puedes procesar PDFs escaneados localmente con
   `Windows.Media.Ocr` o Tesseract aislado.

---

## 2. Atajos principales

| Atajo | Acción |
| :--- | :--- |
| `Ctrl + K` | Paleta de comandos |
| `Ctrl + O` | Importar carpeta |
| `Ctrl + ,` | Ajustes |
| `Ctrl + F` | Buscar en la biblioteca / documento |
| `Ctrl + Shift + T` | Reabrir pestaña cerrada |
| `F5` | Reconciliar biblioteca / **Modo presentación** (lector) |
| `F11` | Modo lectura inmersivo |
| `D` | Vista a doble página |
| `F1` | Ver todos los atajos |
| `Enter` / `Espacio` *(Biblioteca)* | Abrir documento / **Vista rápida (Quick Look)** |
| `Ctrl + 1` / `Ctrl + 2` *(Biblioteca)* | Cuadrícula / lista (`Ctrl + clic` selección múltiple) |
| `→` / `←` *(Lector)* | Página siguiente / anterior |
| `Alt + ←` / `Alt + →` *(Lector)* | Historial de saltos |
| `Ctrl + B` *(Lector)* | Añadir / quitar marcador |
| `Espacio` / `Mayús + Espacio` *(Lector)* | Desplazar |
| `I` *(Lector)* | Panel lateral (**Índ./Capítulos**, **Páginas**, **Notas**, **Marc.**) |
| `Ctrl + \` *(Lector)* | Vista dividida |
| `Ctrl + Shift + R` *(Lector)* | Rotar vista 90° (temporal) |
| `B` / `F` / `C` *(Lector)* | Modo libro (hojear) / ajustar página o ancho / portada suelta |
| `Ctrl + P` *(Lector)* | Imprimir documento |
| `Ctrl + +` / `Ctrl + -` / `Ctrl + 0` *(Lector)* | Zoom / restablecer al 100 % |
| `Esc` | Cerrar diálogo/panel o volver a la biblioteca |

---

## 3. Privacidad y datos locales

- **Sin red ni telemetría:** la aplicación nunca envía datos, métricas ni
  documentos a ningún servidor.
- **Dónde guarda sus datos:**
  - `%LOCALAPPDATA%\Woffices\Docs\`: catálogo (`catalog.redb`), textos
    extraídos (`texts.redb`), índice de búsqueda (`index/`), caché y
    informes de fallo locales (`crashes/`).
  - `%APPDATA%\Woffices\Docs\`: configuración (`config.toml`).
- Puedes exportar e importar un **respaldo portable JSON** de metadatos y
  progreso desde **Ajustes → Índice**.

---

## 4. Edición de PDF (WIP)

La edición integrada en el lector está marcada como **WIP (en desarrollo)**:

- Usa **Guardar copia…** por defecto antes de sustituir un documento original.
- Algunos PDFs complejos (fuentes `Type3`, `Type0` sin `/ToUnicode` o imágenes
  inline) pueden no conservarse de forma exacta tras editar.

---

## 5. Impresión

- Pulsa `Ctrl + P` en el lector o **Imprimir…** en el panel de detalles / menú
  contextual de la biblioteca.
- Puedes elegir impresora local o `Microsoft Print to PDF`, rango de páginas,
  orientación, escala, doble cara, modo imagen (300 DPI) y **Propiedades…**
  del controlador.

---

## 6. Solución de problemas

- **El antivirus bloquea `pdfium.dll` o `woffices.exe`:** añade una exclusión
  manual para la carpeta de instalación o `%LOCALAPPDATA%\Woffices\Docs\runtime\`.
- **Aviso de Windows SmartScreen:** las compilaciones sin certificado EV pueden
  mostrar advertencia la primera vez; verifica el checksum `.sha256` publicado
  junto al instalador/ZIP.
- **Archivos marcados como «Faltantes»:** si moviste un PDF fuera de las
  carpetas vigiladas o en otra unidad, usa **Reubicar archivo…** en el panel de
  detalles para conservar etiquetas y progreso, o **Quitar faltantes** para
  limpiar la ficha del catálogo (no borra archivos del disco).
- **Notificaciones de PDFs nuevos:** las notificaciones nativas con botón
  **Abrir archivo** requieren instalar el **MSI** (registra `Woffices.Docs` y
  `woffices-docs://`); en modo portable se usa un respaldo vía PowerShell.
- **Generar informe de diagnóstico sin datos personales:**
  ```powershell
  woffices --diagnose --out informe.txt
  ```
  El archivo `informe.txt` sustituye tu carpeta de usuario por `<home>` y no
  incluye títulos ni rutas de tus PDFs.
- **Informes de fallo:** si ocurre un cierre inesperado, revisa
  `%LOCALAPPDATA%\Woffices\Docs\crashes\` (máximo 10 archivos, con rutas
  redactadas).
