# ADR-0011 — Catálogo M1 con redb (desviación temporal de SQLite)

**Estado:** Aceptada (temporal) · **Fecha:** 2026-12-07 · **Revisada:** 2026-12-18

## Contexto

ADR-0004 selecciona SQLite (`rusqlite` con `bundled`) para `catalog.db` por su
modelo relacional, migraciones SQL y herramientas. Durante el arranque de M1,
el entorno de desarrollo local (Windows, toolchain por defecto
`stable-x86_64-pc-windows-gnu`) no disponía de compilador C ni de `dlltool`
completo, por lo que no podía compilar SQLite embebido.

Hoy el estado de las toolchains es distinto:

- La toolchain `stable-x86_64-pc-windows-msvc` está instalada y compila el
  workspace en release (`cargo +stable-x86_64-pc-windows-msvc build --release
  --workspace`). Con MSVC, `rusqlite/bundled` sí podría compilarse.
- La toolchain por defecto sigue siendo `x86_64-pc-windows-gnu`, que no trae
  `dlltool.exe` ni `gcc.exe` completos. La build release oficial
  (`build-release.ps1`) usa esa toolchain con un sustituto de `dlltool` y
  `rust-lld`. En ese entorno, las dependencias con C nativo (`rusqlite/bundled`,
  `zstd-sys`) siguen sin compilar.

Se necesita un almacén local, transaccional y verificable que funcione en las
dos toolchains sin bloquear el desarrollo.

## Decisión

Implementar `woffices-store` en M1 sobre **redb** (Rust puro, ACID, archivo
único), detrás de una API de catálogo propia del crate. La persistencia se
mantiene local y no introduce red ni servicios externos.

La desviación sigue vigente porque la toolchain gnu por defecto y la build
release pública no tienen compilador C. MSVC no basta como excusa para volver a
SQLite: obligaría a cambiar de toolchain para compilar o publicar. SQLite sigue
siendo el objetivo de almacenamiento relacional del producto cuando la toolchain
de compilación y publicación pueda compilar `rusqlite` de forma reproducible.

## Consecuencias

- Positivas: compila y se prueba en el entorno actual con la toolchain gnu sin
  instalar toolchains C; transacciones ACID y archivo único; sin FFI.
- Negativas: modelo clave-valor en lugar de SQL; las consultas relacionales del
  diseño (joins por etiquetas, filtros complejos) requieren índices explícitos;
  la migración futura a SQLite exige un exportador/importador.
- Mitigaciones: mantener el esquema conceptual de `05-datos-y-configuracion.md`
  como contrato; aislar redb dentro de `woffices-store`; añadir pruebas de
  contrato sobre la API del catálogo; mantener la migración a SQLite como
  trabajo pendiente.

## Plan para volver a SQLite

No se migra ahora. Se vuelve cuando se cumpla una de estas condiciones:

- La build release y la toolchain por defecto pueden compilar `rusqlite`
  bundled sin parches (por ejemplo, `gcc.exe` y `dlltool.exe` completos en el
  entorno gnu, o MSVC como toolchain oficial de publicación).
- La consulta relacional o el volumen hacen que los índices manuales de redb
  cuesten más que la migración.

Pasos previstos cuando se cumpla la condición:

1. Cambiar `woffices-store` a `rusqlite` con `bundled` detrás de la misma API
   de catálogo (los tipos de dominio no cambian).
2. Exportar desde `catalog.redb` a tablas SQL y escribir un importador que
   migre `documents`, `documents_by_path`, `reading_state`, `reading_stats` y
   `meta`. `texts.redb` no entra en esta migración (ADR-0014).
3. Verificar los datos con pruebas de contrato y de recuento por tabla, y
   activar la migración de esquema de SQLite desde cero.
4. Retirar redb del catálogo y marcar esta ADR como reemplazada.

Alternativa a los pasos 2 y 3: seguir con redb si el coste de los índices
manuales sigue siendo bajo; la migración no es urgente por sí sola.

## Alternativas

- **Instalar MinGW-w64/MSVC Build Tools:** desbloquea `rusqlite` bundled, pero
  añade dependencia del entorno; MSVC ya existe, pero la toolchain gnu por
  defecto y la build release no lo usan.
- **Aplazar persistencia:** dejaba M1 sin catálogo real.
- **`fjall`/otro KV:** opciones viables; se eligió redb por su modelo
  transaccional simple y madurez para un catálogo embebido.
