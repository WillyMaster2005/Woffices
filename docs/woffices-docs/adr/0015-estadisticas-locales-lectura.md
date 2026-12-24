# ADR-0015 — Estadísticas locales de lectura en `reading_stats` (esquema v4)

- **Estado:** Aceptada
- **Fecha:** 2026-12-18
- **Relacionada:** ADR-0008 (local-first, sin red), ADR-0011 (catálogo con redb)

## Contexto

La biblioteca muestra el tiempo de lectura y las páginas leídas por el usuario.
Se necesita un registro sencillo, privado y local que no dependa de la red ni
de telemetría (ADR-0008). El catálogo `catalog.redb` vive en el disco del
usuario y ya guarda `documents` y `reading_state` (ADR-0011).

Se evaluaron dos formas de contar las páginas:

- Un contador suelto de páginas leídas: se infla si el usuario relee una página.
- Un mapa de bits con un bit por página: cuenta páginas distintas y no se infla
  al releer.

## Decisión

1. **Esquema v4 (`crates/woffices-store`).** Se añade la tabla `reading_stats`
   a `catalog.redb`, con clave `document_id`. La migración v4
   (`migrations.rs::create_reading_stats`) crea la tabla y sube
   `SCHEMA_VERSION` de 3 a 4. La migración es transaccional e idempotente, como
   las anteriores (ADR-0012).
2. **Registro mínimo (`ReadingStatsRecord`).** Solo tres campos:
   `document_id`, `seconds_read` y `pages_seen`. `pages_seen` es un mapa de
   bits en `Vec<u8>`: un bit por página, con la página base 0. No se guardan
   `first_opened_at`, `open_count` ni `last_read_at`; la última lectura ya está
   en `documents.last_opened_at`.
3. **Páginas sin duplicar (`apps/woffices/src/stats.rs`).** `mark_page` marca
   un bit, `merge_bitmaps` une dos mapas con OR bit a bit y `count_pages` suma
   los bits activos. Al releer una página, el bit ya estaba marcado y no suma.
4. **Medición por sesión (`ReadingSession`).** El tiempo solo suma si la ventana
   tiene foco y hubo interacción reciente. Cada fotograma limita el avance a
   1 s para no contar pausas del sistema. Una página cuenta como leída tras 2 s
   de permanencia; también se marca la página derecha visible, si existe.
   El acumulado se vuelca a disco en los puntos de guardado del lector y cada
   60 s. La estadística no depende de `restore_position`.
5. **Sin pantalla propia.** La v1 no añade una pantalla de estadísticas. La
   pantalla de Ajustes muestra un bloque compacto con el tiempo total, las
   páginas leídas, los documentos «Sin leer» (reutiliza `DocumentScope::Unread`,
   que mira `last_opened_at`) y un botón «Reiniciar estadísticas».
6. **Limpieza al borrar.** Al borrar un documento se borra también su fila de
   `reading_stats`, porque redb no tiene borrado en cascada. `reset_reading_stats`
   vacía la tabla entera.

## Consecuencias

- Positivas: solo en disco, sin red ni telemetría; las páginas se cuentan sin
  duplicados; el registro es pequeño (un bit por página) y el esquema anterior
  sigue abriendo con la migración v4.
- Negativas: redb no tiene integridad referencial, así que el borrado de
  `reading_stats` depende del código que borra documentos; el mapa de bits crece
  con el número de páginas del PDF; el tiempo es aproximado (foco, interacción
  reciente y tope por fotograma).
- Mitigaciones: pruebas unitarias de `mark_page`, `merge_bitmaps` y `tick`; los
  recuentos se guardan una vez por refresco; `pages_seen` se vacía al volcar y
  se fusiona con OR antes de guardar.

## Alternativas

- **Contador suelto de páginas:** más simple, pero se infla al releer.
- **Rangos de páginas:** ahorran bytes en PDFs largos, pero se solapan y
  complican la unión y el recuento; el mapa de bits tiene un coste constante
  por página.
- **Registro con `first_opened_at`, `open_count` y `last_read_at`:** duplica
  datos que ya están en `documents` y añade campos que la v1 no muestra.
- **Interruptor en Ajustes:** se descarta en la v1; no hay que depender de
  `restore_position` ni añadir estado de configuración para activar la
  estadística.
- **Tabla por documento en la pantalla de estadísticas:** excede la v1; el
  bloque compacto en Ajustes cubre las cifras pedidas.
