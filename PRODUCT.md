# Product Specification: Visor PDF Rust (Impeccable Edition)

## 1. Propósito y audiencia
Lector PDF nativo para Windows pensado para quien lee durante mucho tiempo (libros, papers, documentación, facturas) y necesita:
- Flujo de lectura continuo, sin recargas ni saltos bruscos entre hojas.
- Interfaz que no canse la vista y responda de inmediato.
- Bajo consumo de memoria incluso con documentos largos.

## 2. Experiencia de usuario y modos

- **Modo Operate (cabecera y navegación)**:
  - Barra compacta con apertura de archivo, índice plegable, navegación de páginas con entrada numérica directa, zoom continuo, "Ajustar al ancho" calculado desde el viewport y selector de tema de hoja en un clic.
  - Cero distracciones: la barra no compite con el contenido.

- **Modo Read (lienzo central)**:
  - Las páginas se disponen **en fila** en un `ScrollArea` vertical; al desplazarse, la siguiente hoja entra en pantalla de forma natural.
  - Zoom suave con anclaje en el punto de lectura, arrastre y rueda para navegar.
  - Fondo antirreflejo que acompaña la tonalidad de la hoja.

- **Empty State (sin archivo)**:
  - Zona de bienvenida con dropzone interactiva, botón de apertura y atajos de teclado visibles.

## 3. Arquitectura y rendimiento
- `PdfEngine` mantiene el documento abierto y expone operaciones por canal a un hilo de render; la UI nunca bloquea al rasterizar.
- Caché acotada de texturas: se renderizan las páginas visibles ±1 y se liberan las que quedan lejos.
- Render progresivo: pasada rápida inmediata, pasada nítida tras 160 ms de inactividad; las peticiones que quedan obsoletas (generación cambiada o página fuera de pantalla) se cancelan en el worker.
- Presupuesto de píxeles por pasada (2 M / 3,5 M) y resolución interna máxima de 8192 px para evitar texturas descomunales en zooms altos.
- Filtros de tema con LUT entera de 256 entradas y aritmética fija, sin conversiones `f32` por píxel.
- Extracción de PDFium portable con nombre de archivo versionado y escritura atómica.

## 4. Plataforma
La distribución actual apunta a Windows x64 con PDFium (`pdfium.dll`). El código de UI es multiplataforma gracias a eframe; soportar otros sistemas requiere proporcionar la biblioteca nativa de PDFium correspondiente.
