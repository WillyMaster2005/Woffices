# ADR-0012 — Convenciones tipo Laravel dentro del workspace Rust

**Estado:** Aceptada · **Fecha:** 2026-12-08

## Contexto

El producto es una aplicación de escritorio local-first para Windows: no hay
red, no hay cuentas y el render usa PDFium aislado en el proceso hijo `--pdf-worker`
([ADR-0021](0021-aislamiento-pdfium-proceso-hijo.md),
[ADR-0008](README.md#adr-0008--local-first-sin-red-por-defecto),
[ADR-0006](README.md#adr-0006--hilos-dedicados-sin-runtime-async)). Durante M1 el código
resolvió a mano varios problemas que un framework con convenciones ya resuelve:
el estado del documento se persiste como cadena y se revalida al leer, el
esquema solo se crea (no evoluciona), las rutas de datos están en duro en
`apps/woffices` y la biblioteca filtra en memoria todos los registros.

Se evaluó reescribir el producto con **Laravel Rust** (beta del 2026-12-01,
framework web sobre Axum y Tokio, con routing, sesiones, Inertia y colas). Se
descartó: es un framework de servidor y obligaría a subir o servir los PDFs,
introducir red y `async`, y renunciar a los presupuestos de
`01-requisitos.md` (búsqueda p95 ≤ 80 ms sobre 50 000 documentos locales,
≤ 200 MB en reposo, funcionamiento con la red deshabilitada). Sería otro
producto, no otra implementación del mismo.

## Decisión

Mantener el workspace y la UI nativa, y adoptar de Laravel solo sus
**convenciones**, no su runtime ni su modelo de despliegue:

1. **Migraciones versionadas.** `woffices-store/src/migrations.rs` contiene una
   lista ordenada de pasos `Migration { version, apply }`. Cada paso se ejecuta
   en su propia transacción de escritura junto con la actualización de
   `meta.schema_version`, de modo que un cierre forzado deja la base en la
   versión anterior íntegra. La versión soportada vive en
   `schema::SCHEMA_VERSION`.
2. **Modelos tipados.** `DocumentRecord.status` usa `DocumentStatus` del
   dominio, serializado con `#[serde(rename_all = "snake_case")]` para conservar
   exactamente los valores que M1 ya escribía (`pending`, `ready`, …). No se
   admiten estados inválidos en memoria.
3. **Compatibilidad declarada.** Los campos opcionales llevan `#[serde(default)]`
   para que un registro antiguo siga abriendo si el modelo crece.
4. **Query objects (implementado en Fase 2).** `DocumentFilter` —ámbito,
   búsqueda y `SortKey`— vive en `woffices-core/src/query.rs`. El registro del
   catálogo implementa `QueryDocument` y `CatalogStore::query` aplica el filtro
   y el orden en una sola pasada. La UI dibuja lo que recibe y solo vuelve a
   consultar cuando cambia el ámbito o la búsqueda: ya no recorre el catálogo
   ni recalcula los recuentos en cada frame, llegan con el refresco.
   El único recuento que calcula el anfitrión es el de la barra lateral y la de
   estado (`LibraryCounts`), una vez por refresco.
5. **Configuración tipada (implementado en Fase 3).** `apps/woffices/src/config.rs`
   deserializa `config.toml` a secciones tipadas con `serde` + `toml`, siguiendo
   el esquema de `05-datos-y-configuracion.md` §5. Cada sección se valida por
   separado: una sección inválida vuelve a sus valores por defecto y deja un
   aviso, sin arrastrar al resto. Los valores fuera de rango se acotan, las
   claves desconocidas se avisan y `[privacy]` no puede activarse. Las rutas
   del perfil viven en `paths.rs` y respetan `WOFFICES_DATA_DIR` y
   `WOFFICES_CONFIG`; desapareció la ruta en duro del catálogo.
   Pendiente: escritura atómica con `.bak` y migración de formato, que llegarán
   con la pantalla de Ajustes (los avisos ya se muestran en la biblioteca).
6. **CLI como Artisan (implementado en Fase 3).** `apps/woffices/src/cli.rs`
   interpreta `--import <dir>`, `--search <texto>` y `--diagnose` sin
   dependencias nuevas y sin abrir la interfaz. `--search` usa el query object
   de la Fase 2 (título y autor hasta que exista el índice de M2) y `--diagnose`
   imprime versiones, esquema, rutas redactadas con `<home>`, recuentos por
   estado y los avisos de configuración, sin títulos ni rutas de usuario.
   Límite conocido: el binario de release usa el subsistema `windows`, así que
   sin consola adjunta estos comandos terminan con código de error; el
   empaquetado de M5 resolverá la consola (binario auxiliar o `AttachConsole`,
   que no puede vivir fuera de `woffices-pdf` por la regla de `unsafe`).
7. **Un solo crate de configuración.** `woffices-core` no conoce `toml`: la
   configuración es un asunto de la capa de aplicación, igual que las rutas del
   perfil.
8. **Rutas canónicas sin prefijo verbatim.** `std::fs::canonicalize` devuelve en
   Windows una ruta verbatim (`\\?\C:\...`), que la biblioteca, `--search` y
   `--diagnose` mostraban al usuario. `woffices_core::strip_verbatim_prefix`
   quita solo el prefijo: `woffices_import::canonical_path` sigue resolviendo
   enlaces y `..` antes de guardar. La migración v3 limpia las fichas que ya
   estaban guardadas y reconstruye `documents_by_path`, así que el catálogo de
   un usuario queda coherente sin reimportar.

### Lo que no se adopta

- **Runtime async ni servidor HTTP.** ADR-0006 sigue vigente: hilos y canales.
- **Contenedor con reflexión o facades.** La composición explícita en
  `apps/woffices` es el contenedor.
- **ORM dinámico.** El acceso a datos sigue siendo código tipado sobre redb;
  nada de consultas construidas en tiempo de ejecución.
- **Cualquier dependencia de red.** ADR-0008 no se modifica.

## Consecuencias

- Positivas: evolución del esquema auditable y repetible; estados imposibles
  representables fuera del dominio; menos cadenas mágicas; un catálogo de M1
  existente se abre y se repara sin perder fichas; cero dependencias nuevas.
- Negativas: una migración adicional que mantener por cambio de esquema; el
  catálogo real de un usuario se reescribe una vez al arrancar (coste lineal en
  el número de fichas, medido en milisegundos para 10 000 documentos).
- Mitigaciones: cada paso es idempotente y transaccional; las pruebas escriben
  un catálogo con el formato exacto de M1 y comprueban que no se pierde ninguna
  ficha ni se deja el índice de rutas inconsistente.
- Regla: si el código y este ADR discrepan, gana el ADR y se corrige el código
  o se registra una ADR nueva.

## Alternativas

- **Laravel Rust como base del producto:** descartado por lo expuesto en el
  contexto (producto web, red obligatoria, pérdida de presupuestos).
- **Loco (Rust on Rails):** mismas razones; es un framework de servidor.
- **Dejar el modelo como cadenas:** menos trabajo ahora, pero traslada la
  validación a cada lectura y hace imposible detectar un estado corrupto al
  escribir.
- **Migrar a SQLite en esta fase:** cambiaría el almacén y el esfuerzo de
  migración a la vez; ADR-0011 mantiene redb como desviación temporal.
