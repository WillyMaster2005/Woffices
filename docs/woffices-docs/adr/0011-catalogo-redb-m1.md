# ADR-0011 — Catálogo M1 con redb (desviación temporal de SQLite)

**Estado:** Aceptada (temporal) · **Fecha:** 2026-12-07

## Contexto

ADR-0004 selecciona SQLite (`rusqlite` con `bundled`) para `catalog.db` por su
modelo relacional, migraciones SQL y herramientas. Durante el arranque de M1,
el entorno de desarrollo local (Windows, toolchain `stable-x86_64-pc-windows-gnu`)
no dispone de compilador C, por lo que no puede compilar SQLite embebido.

Se necesita un almacén local, transaccional y verificable para implementar el
catálogo de M1 sin bloquear el desarrollo.

## Decisión

Implementar `woffices-store` en M1 sobre **redb** (Rust puro, ACID, archivo
único), detrás de una API de catálogo propia del crate. La persistencia se
mantiene local y no introduce red ni servicios externos.

SQLite sigue siendo el objetivo de almacenamiento relacional del producto.
Esta decisión se revisará cuando exista toolchain C en local/CI o cuando se
evalúe `rusqlite` con enlazado a una SQLite del sistema de forma reproducible.

## Consecuencias

- Positivas: compila y se prueba en el entorno actual sin instalar toolchains C;
  transacciones ACID y archivo único; sin FFI.
- Negativas: modelo clave-valor en lugar de SQL; las consultas relacionales del
  diseño (joins por etiquetas, filtros complejos) requerirán índices explícitos;
  la migración futura a SQLite exigirá un exportador/importador.
- Mitigaciones: mantener el esquema conceptual de `05-datos-y-configuracion.md`
  como contrato; aislar redb dentro de `woffices-store`; añadir pruebas de
  contrato sobre la API del catálogo; registrar la migración a SQLite como
  trabajo pendiente antes de M2/M3 si la búsqueda/consulta lo exige.

## Alternativas

- Instalar MinGW-w64/MSVC Build Tools: desbloquea `rusqlite` bundled, pero
  añade dependencia del entorno y no estaba disponible en esta sesión.
- Aplazar persistencia: dejaba M1 sin catálogo real.
- `fjall`/otro KV: opciones viables; se eligió redb por su modelo transaccional
  simple y madurez para un catálogo embebido.
