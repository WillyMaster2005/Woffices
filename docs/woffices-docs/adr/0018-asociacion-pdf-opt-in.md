# ADR-0018 — Asociación opt-in de `.pdf` en Windows sin robar el predeterminado

**Estado:** Aceptada · **Fecha:** 2026-12-23

**Contexto:** `07 — Distribución` §3 exige que el usuario pueda abrir PDFs con
Woffices desde el Explorador de Windows, pero con asociación **opt-in** y sin
arrebatar la aplicación predeterminada a otro lector. El MVP se distribuye como
ejecutable portable (`dist\woffices.exe`) además del futuro MSI, así que la
asociación debe poder registrarse sin instalador ni privilegios de
administrador. `woffices-ui` no debe conocer el registro de Windows y el
workspace tiene `unsafe_code = "deny"` fuera de `woffices-pdf`.

**Decisión:** registrar un ProgID propio por usuario en `HKCU` desde la capa de
aplicación (`apps/woffices/src/platform.rs`) mediante `winreg` (MIT, sin
`unsafe` propio):

| Clave | Valor | Función |
| :--- | :--- | :--- |
| `HKCU\Software\Classes\WofficesDocs.pdf` | `Documento PDF (Woffices Docs)` | ProgID de Woffices |
| `…\WofficesDocs.pdf\DefaultIcon` | `"<exe>",0` | Icono del ejecutable |
| `…\WofficesDocs.pdf\shell\open` | `Abrir con Woffices Docs` | Verbos de apertura |
| `…\WofficesDocs.pdf\shell\open\command` | `"<exe>" "%1"` | Abre el PDF recibido |
| `HKCU\Software\Classes\.pdf\OpenWithProgIds\WofficesDocs.pdf` | `""` | Anuncia Woffices en «Abrir con» |
| `HKCU\Software\Microsoft\Windows\CurrentVersion\App Paths\woffices.exe` | `<exe>` | Resolución por el shell |

- **Nunca** se escribe en `FileExts\.pdf\UserChoice`: la app predeterminada la
  elige el usuario en Windows. La interfaz ofrece «Elegir como predeterminada en
  Windows», que abre `ms-settings:defaultapps`.
- La opción vive en **Ajustes > Archivos**, con estado visible (icono + texto +
  color) y botones «Añadir a «Abrir con»» / «Quitar de «Abrir con»».
- También existen los subcomandos `woffices --register-pdf` y
  `woffices --unregister-pdf` para registro por script sin abrir la GUI.
- Quitar la asociación elimina solo las entradas propias de Woffices y elimina
  `App Paths` únicamente si apunta a este ejecutable; no toca otros lectores.
- El comando registrado pasa el PDF como argumento a `woffices <archivo.pdf>`,
  que ya abre el archivo en su ruta original sin copiarlo.

**Consecuencias**

- Positivas: sin administrador, sin instalador, sin red ni telemetría;
  reversible; compatible con la política local-first y con el workspace
  hexagonal (solo `apps/woffices` depende de `winreg`). No se añade `unsafe`.
- Negativas: la lista «Abrir con» del Explorador puede requerir reabrir la
  ventana para reflejar el cambio; cambiar la app predeterminada sigue siendo
  un paso manual del usuario porque Windows protege `UserChoice`.
- Riesgos: si el ejecutable se mueve o se actualiza en otra ruta, el ProgID
  queda apuntando a la copia anterior; la UI detecta «Otra instalación
  registrada» y permite reapuntar a la copia actual con un clic.

**Alternativas**

- Escribir `UserChoice` directamente: Windows lo protege con hash y supondría
  forzar el predeterminado, en contra de la política de diseño.
- Instalador MSI con tabla `Registry`: aún no existe en el MVP y no sirve para
  el ejecutable portable; se reutilizará este mismo ProgID cuando se añada.
- Llamadas a la API de Windows vía FFI: exigiría `unsafe` fuera de
  `woffices-pdf`, prohibido por el workspace; `winreg` resuelve el registro en
  Rust seguro con licencia MIT.
