//! Aislamiento y endurecimiento Win32 del proceso hijo `--pdf-worker` (ADR-0021).
//!
//! Encapsula el `Job Object` por hijo (límite de memoria de 2 GiB, `ActiveProcessLimit = 1`,
//! `KILL_ON_JOB_CLOSE` y restricciones UI básicas), `SetErrorMode`, bloqueo de imágenes remotas
//! o de baja integridad y reducción de privilegios del token antes de cargar PDFium.

#![expect(
    unsafe_code,
    reason = "Excepción documentada en AGENTS.md §4 y ADR-0021: Job Object por hijo y SetErrorMode para contener memoria, subprocesos y diálogos de crash."
)]

use std::ffi::c_void;
use std::os::windows::io::AsRawHandle;
use std::process::Child;
use std::ptr::null;

const JOB_OBJECT_BASIC_UI_RESTRICTIONS_CLASS: i32 = 4;
const JOB_OBJECT_EXTENDED_LIMIT_INFORMATION_CLASS: i32 = 9;
const JOB_OBJECT_LIMIT_ACTIVE_PROCESS: u32 = 0x0000_0008;
const JOB_OBJECT_LIMIT_PROCESS_MEMORY: u32 = 0x0000_0100;
const JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE: u32 = 0x0000_2000;
// Restricciones UI básicas para impedir que un PDF comprometa portapapeles,
// parámetros del sistema, escritorio o cierre de sesión.
const JOB_OBJECT_UILIMIT_READCLIPBOARD: u32 = 0x0000_0002;
const JOB_OBJECT_UILIMIT_WRITECLIPBOARD: u32 = 0x0000_0004;
const JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS: u32 = 0x0000_0008;
const JOB_OBJECT_UILIMIT_DISPLAYSETTINGS: u32 = 0x0000_0010;
const JOB_OBJECT_UILIMIT_GLOBALATOMS: u32 = 0x0000_0020;
const JOB_OBJECT_UILIMIT_DESKTOP: u32 = 0x0000_0040;
const JOB_OBJECT_UILIMIT_EXITWINDOWS: u32 = 0x0000_0080;
const UI_RESTRICTIONS_MASK: u32 = JOB_OBJECT_UILIMIT_READCLIPBOARD
    | JOB_OBJECT_UILIMIT_WRITECLIPBOARD
    | JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS
    | JOB_OBJECT_UILIMIT_DISPLAYSETTINGS
    | JOB_OBJECT_UILIMIT_GLOBALATOMS
    | JOB_OBJECT_UILIMIT_DESKTOP
    | JOB_OBJECT_UILIMIT_EXITWINDOWS;
const PROCESS_IMAGE_LOAD_POLICY: i32 = 10;
const MITIGATION_NO_REMOTE_IMAGES: u32 = 0x0000_0001;
const MITIGATION_NO_LOW_MANDATORY_IMAGES: u32 = 0x0000_0002;
const TOKEN_ADJUST_PRIVILEGES: u32 = 0x0020;
/// Tope de memoria por proceso hijo PDFium (2 GiB) para frenar PDFs bomba.
const MAX_CHILD_MEMORY_BYTES: usize = 2 * 1024 * 1024 * 1024;
const SEM_FAILCRITICALERRORS: u32 = 0x0001;
const SEM_NOGPFAULTERRORBOX: u32 = 0x0002;

#[repr(C)]
struct BasicUiRestrictions {
    ui_restrictions_class: u32,
}

#[repr(C)]
struct ImageLoadPolicy {
    flags: u32,
}

#[repr(C)]
struct IoCounters {
    read_operation_count: u64,
    write_operation_count: u64,
    other_operation_count: u64,
    read_transfer_count: u64,
    write_transfer_count: u64,
    other_transfer_count: u64,
}

#[repr(C)]
struct BasicLimitInfo {
    per_process_user_time_limit: i64,
    per_job_user_time_limit: i64,
    limit_flags: u32,
    minimum_working_set_size: usize,
    maximum_working_set_size: usize,
    active_process_limit: u32,
    affinity: usize,
    priority_class: u32,
    scheduling_class: u32,
}

#[repr(C)]
struct ExtendedLimitInfo {
    basic_limit_information: BasicLimitInfo,
    io_info: IoCounters,
    process_memory_limit: usize,
    job_memory_limit: usize,
    peak_process_memory_used: usize,
    peak_job_memory_used: usize,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateJobObjectW(attributes: *const c_void, name: *const u16) -> *mut c_void;
    fn SetInformationJobObject(
        job: *mut c_void,
        info_class: i32,
        info: *const c_void,
        info_len: u32,
    ) -> i32;
    fn AssignProcessToJobObject(job: *mut c_void, process: *mut c_void) -> i32;
    fn CloseHandle(handle: *mut c_void) -> i32;
    fn SetErrorMode(mode: u32) -> u32;
    fn GetCurrentProcess() -> *mut c_void;
    fn SetProcessMitigationPolicy(
        mitigation_policy: i32,
        buffer: *const c_void,
        length: usize,
    ) -> i32;
}

#[link(name = "advapi32")]
unsafe extern "system" {
    fn OpenProcessToken(
        process_handle: *mut c_void,
        desired_access: u32,
        token_handle: *mut *mut c_void,
    ) -> i32;
    fn AdjustTokenPrivileges(
        token_handle: *mut c_void,
        disable_all_privileges: i32,
        new_state: *const c_void,
        buffer_length: u32,
        previous_state: *mut c_void,
        return_length: *mut u32,
    ) -> i32;
}

/// Job Object dedicado a un único proceso hijo (`ActiveProcessLimit = 1`,
/// `ProcessMemoryLimit = 2 GiB`, `KILL_ON_JOB_CLOSE`).
pub(crate) struct ChildJob {
    handle: usize,
}

impl ChildJob {
    pub(crate) fn assign(child: &Child) -> Option<Self> {
        // SAFETY: CreateJobObjectW acepta punteros nulos para crear un Job Object anónimo.
        let handle = unsafe { CreateJobObjectW(null(), null()) };
        if handle.is_null() {
            return None;
        }
        // SAFETY: ExtendedLimitInfo es un struct #[repr(C)] de enteros/tamaños donde cero es válido.
        let mut info: ExtendedLimitInfo = unsafe { std::mem::zeroed() };
        info.basic_limit_information.limit_flags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
            | JOB_OBJECT_LIMIT_ACTIVE_PROCESS
            | JOB_OBJECT_LIMIT_PROCESS_MEMORY;
        info.basic_limit_information.active_process_limit = 1;
        info.process_memory_limit = MAX_CHILD_MEMORY_BYTES;

        // SAFETY: `info` vive durante la llamada y su longitud coincide con `size_of::<ExtendedLimitInfo>()`.
        let ok = unsafe {
            SetInformationJobObject(
                handle,
                JOB_OBJECT_EXTENDED_LIMIT_INFORMATION_CLASS,
                (&raw const info).cast(),
                std::mem::size_of::<ExtendedLimitInfo>() as u32,
            )
        };
        if ok == 0 {
            // SAFETY: `handle` pertenece exclusivamente a esta función y no se usará más.
            unsafe {
                let _ = CloseHandle(handle);
            }
            return None;
        }
        let ui_limits = BasicUiRestrictions {
            ui_restrictions_class: UI_RESTRICTIONS_MASK,
        };
        // SAFETY: `ui_limits` vive durante la llamada y su tamaño coincide con la clase 4.
        // Si el SO rechaza alguna restricción, conservamos al menos los límites de memoria/proceso.
        unsafe {
            let _ = SetInformationJobObject(
                handle,
                JOB_OBJECT_BASIC_UI_RESTRICTIONS_CLASS,
                (&raw const ui_limits).cast(),
                std::mem::size_of::<BasicUiRestrictions>() as u32,
            );
        }
        let proc_handle = child.as_raw_handle();
        // SAFETY: `handle` y `proc_handle` son handles Win32 válidos; si falla la asignación
        // (p. ej. un entorno contenedorizado restrictivo) se libera el Job Object sin abortar.
        let assigned = unsafe { AssignProcessToJobObject(handle, proc_handle.cast()) };
        if assigned == 0 {
            // SAFETY: `handle` pertenece exclusivamente a esta función.
            unsafe {
                let _ = CloseHandle(handle);
            }
            return None;
        }
        Some(Self {
            handle: handle as usize,
        })
    }
}

impl Drop for ChildJob {
    fn drop(&mut self) {
        let handle = self.handle as *mut c_void;
        // SAFETY: `self.handle` fue creado por `CreateJobObjectW` y se cierra una sola vez en `Drop`.
        unsafe {
            let _ = CloseHandle(handle);
        }
    }
}

pub(crate) fn suppress_error_dialogs() {
    // SAFETY: `SetErrorMode` modifica solo la máscara de diálogos de error del proceso actual (`--pdf-worker`).
    unsafe {
        let _ = SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX);
    }
}

/// Endurece el proceso hijo `--pdf-worker` antes de cargar PDFium:
/// bloquea imágenes/DLL remotas o de baja integridad y desactiva privilegios
/// opcionales del token sin impedir leer PDFs del usuario ni imprimir.
pub(crate) fn harden_child_process() {
    let policy = ImageLoadPolicy {
        flags: MITIGATION_NO_REMOTE_IMAGES | MITIGATION_NO_LOW_MANDATORY_IMAGES,
    };
    // SAFETY: `policy` es un struct #[repr(C)] válido durante toda la llamada.
    unsafe {
        let _ = SetProcessMitigationPolicy(
            PROCESS_IMAGE_LOAD_POLICY,
            (&raw const policy).cast(),
            std::mem::size_of::<ImageLoadPolicy>(),
        );
    }
    let mut token: *mut c_void = std::ptr::null_mut();
    // SAFETY: `GetCurrentProcess` devuelve el pseudohandle válido del proceso actual;
    // `token` se escribe solo si `OpenProcessToken` devuelve != 0 y se cierra antes de salir.
    unsafe {
        if OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES, &raw mut token) != 0
            && !token.is_null()
        {
            let _ = AdjustTokenPrivileges(
                token,
                1,
                null(),
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            );
            let _ = CloseHandle(token);
        }
    }
}
