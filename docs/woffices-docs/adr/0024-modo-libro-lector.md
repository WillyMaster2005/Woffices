# ADR-0024 — Modo libro (*Hojear*) en el lector

- **Estado:** Aceptada
- **Fecha:** 2026-12-31

## Contexto

La vista `two_page` (`D`) existente empareja `(1, 2)`, `(3, 4)`, `(5, 6)` con
separación fija (`SPREAD_GAP = 16 px`) y desplazamiento vertical continuo. Para
novelas, ensayos y libros técnicos esto presenta dos carencias:

1. La portada aparece pegada a la página 2, desfasando pares e impares.
2. Las páginas siguientes asoman debajo del viewport, rompiendo la lectura
   calmada por pliegos.

Al mismo tiempo, `AGENTS.md §6` y `egui-perf-check` descartan efectos *page
curl* 3D, texturas artificiales o bucles de repintado continuos en reposo.

## Decisión

Añadir un **Modo libro (*Hojear*)** como vista discreta del lector:

1. **Módulo puro en `crates/woffices-ui/src/reader/book.rs`:**
   - Agrupación de pliegos con **portada suelta** opcional (`[1]`, `[2, 3]`,
     `[4, 5]`…) y garantía de ida y vuelta en `book_page_spread`.
   - Encaje centrado del pliego actual sin hueco en el lomo (`left.max.x ==
     right.min.x`), soportando páginas de distinto tamaño y PDFs de 1 página.
   - Estética editorial sobria: sombra suave del pliegue con un único
     `egui::Mesh` calibrado para hojas claras y oscuras, más hasta 5 trazos
     planos de canto por lado proporcionales al progreso.
   - Transición opcional corta de `140 ms` (deslizamiento lateral breve y
     opacidad `0.86..1.0`) que respeta `Theme::reduce_motion()` y se reemplaza
     inmediatamente ante pulsaciones rápidas.
2. **Coordinación en `apps/woffices`:**
   - Precarga `RenderQuality::Sharp` del pliego actual y vecinos (máximo 3
     pliegos / 6 páginas en `page_views`) reutilizando
     `prune_and_prioritize_window` en `reader_render.rs`.
   - Enfriamiento de rueda de `160 ms` idéntico al modo presentación.
   - **Exclusión mutua** con Edición, Vista dividida y Presentación sin alterar
     `self.zoom` ni la posición del modo continuo.
   - Controles sin recargar la barra superior: botón en el HUD inferior, atajos
     `B` (entrar/salir), `F` (pliego completo ↔ ancho de ventana con scroll
     vertical), `Ctrl + rueda` (zoom fino `0.85–2.2×`), `F11` (sin barras), `C`
     (portada suelta), `←/→/Espacio/clic/rueda` (hojear), `Esc` (salir),
     entrada en `Ctrl + K` y `F1`, con paridad `es`/`en`.

## Consecuencias

- **Positivas:** lectura natural de libros y manuales con cero dependencias
  nuevas, memoria acotada (`≤ 6` hojas), `0 %` CPU en reposo fuera de los
  `140 ms` de giro y compatibilidad total con los 4 temas de hoja y rotación
  temporal (`Ctrl + Shift + R`).
- **Negativas / límites:** el modo libro no habilita edición ni selección de
  texto ni HUD de zoom manual (el encaje es automático por pliego). Para
  anotar o buscar visualmente se vuelve al modo continuo (`B` / `Esc`).

## Alternativas descartadas

- **Animación *page curl* 3D:** coste elevado en CPU/GPU con `egui`, mayor
  latencia al hojear rápido y estética recargada frente al sistema visual de
  Woffices Docs.
- **Botón dedicado adicional en la barra superior:** añadía densidad junto a
  `Vista dividida`, `Presentación` y `Pantalla completa`; el HUD inferior más
  `B` y `Ctrl + K` mantienen la cabecera despejada.
