# ADR-0019 — Notificaciones nativas de Windows (`AUMID` propio y protocolo `woffices-docs://`)

**Estado:** Aceptada · **Fecha:** 2026-12-25

## Contexto

Los usuarios piden recibir un aviso nativo de Windows cuando el vigilante de
carpetas (`notify`) detecta PDFs nuevos mientras Woffices Docs está abierto.
Debemos respetar tres restricciones del proyecto:

1. **Sin red, telemetría ni servicio residente:** no se instala un demonio en
   segundo plano ni se añade inicio automático con Windows. Los archivos añadidos
   con la app cerrada se importan al arrancar (`scan_on_startup`) sin ráfagas de
   avisos.
2. **Sin `unsafe` fuera de `woffices-pdf`:** el workspace mantiene
   `unsafe_code = "deny"`, así que no se añade FFI Win32 ni un servidor COM
   nativo.
3. **Compatibilidad con PowerShell 5.1 y ejecución portable:** en Windows
   PowerShell 5.1, `Register-ObjectEvent` falla sobre eventos WinRT
   (`INVALID_REGISTRATION`), por lo que no puede usarse para capturar clics.

## Decisión

Emitir toasts nativos mediante WinRT `ToastNotificationManager` desde
`apps/woffices/src/platform.rs`, usando **identidad propia (`AUMID`) + protocolo
`woffices-docs://`** cuando el instalador MSI está presente:

1. **Preferencia y prueba.** Se añade `[ingest].notify_new_pdfs` (por defecto
   `true`) y un botón **Probar** en **Ajustes → Biblioteca**. El vigilante de
   carpetas dispara la notificación aunque `scan_on_startup` sea `false`.
2. **Envío sin suscripciones WinRT.** Se ejecuta un comando oculto de
   PowerShell (`CREATE_NO_WINDOW`) que recibe XML y `AppId` por variables de
   entorno (`WOFFICES_TOAST_XML`, `WOFFICES_TOAST_APP_ID`) y llama directamente
   a `CreateToastNotifier(...).Show($toast)`.
3. **Identidad en el MSI (`installer/woffices-docs.wxs`, `MainFeature`).** Sin
   privilegios de administrador (`HKCU`) y con `ForceDeleteOnUninstall="yes"`:
   - Empaqueta `assets\logo-woffices.png` en `[INSTALLFOLDER]`.
   - Añade `System.AppUserModel.ID = Woffices.Docs` al acceso directo del Menú
     Inicio.
   - Registra `HKCU\Software\Classes\AppUserModelId\Woffices.Docs`
     (`DisplayName`, `IconUri`, `IconBackgroundColor`, `ShowInSettings`).
   - Registra el protocolo `HKCU\Software\Classes\woffices-docs` apuntando a
     `"[INSTALLFOLDER]woffices.exe" "%1"`.
   - No modifica `PdfOpenWithFeature` ni `UserChoice` de `.pdf`.
4. **Respaldo portátil/debug.** Si `AppUserModelId\Woffices.Docs` o el comando
   del protocolo no existen en `HKCU`, se usa el `AppId` de Windows PowerShell
   añadiendo el prefijo `Woffices Docs · ` al título y omitiendo el botón de
   protocolo para que las notificaciones sigan funcionando sin MSI.
5. **Activación segura (`woffices-docs://`).** Con la identidad registrada, el
   toast incluye botón **Abrir archivo** (o **Abrir biblioteca** si hay varios
   PDFs) con `activationType="protocol"`. `platform::parse_protocol_arg`
   decodifica percent-encoding UTF-8 y rechaza rutas de red/UNC, `\\?\UNC\`,
   rutas relativas, caracteres de control y cualquier extensión distinta de
   `.pdf`. `cli.rs` abre el archivo o lo reenvía mediante `single_instance`.

## Consecuencias

- **Positivas:** cero dependencias nuevas, cero `unsafe`, cero procesos en
  segundo plano cuando la app está cerrada, experiencia nativa con nombre/icono
  propios al instalar el MSI y respaldo funcional en builds portátiles/debug.
- **Negativas:** sin MSI el toast muestra el encabezado/icono de Windows
  PowerShell y no ofrece botón **Abrir archivo**. Al cerrar la app no se
  detectan PDFs en tiempo real hasta volver a abrirla.
- **Mitigaciones:** el instalador MSI actualiza e instala las claves de `HKCU`
  automáticamente y las limpia al desinstalar. La validación estricta de URI
  evita sondas SMB/UNC o ejecución de tipos no PDF.

## Alternativas

- **Demonio residente o bandeja del sistema activa por defecto:** descartado por
  consumo de memoria y por ir contra la filosofía ligera y sin intrusión del
  producto (podría evaluarse como opción *opt-in* futura).
- **Servidor COM (`CustomActivator`) en Rust/WinRT:** requeriría nuevas
  dependencias y código `unsafe`/FFI fuera de `woffices-pdf`.
- **`Register-ObjectEvent` en PowerShell 5.1:** probado y descartado porque
  falla con `INVALID_REGISTRATION` en eventos WinRT antes de mostrar el toast.
