use std::cmp::Reverse;
use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../../assets/logo-woffices.ico");

    let mut res = winresource::WindowsResource::new();
    res.set_icon("../../assets/logo-woffices.ico");
    res.set("ProductName", "Woffices Docs");
    res.set("FileDescription", "Woffices Docs");

    if let Err(gnu_err) = res.compile() {
        let is_gnu = env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu");
        if is_gnu && cfg!(windows) {
            if let Err(rc_err) = compile_with_rc_and_cvtres(&res) {
                println!(
                    "cargo:warning=No se pudo incrustar el icono del ejecutable: {gnu_err} (alternativa rc/cvtres: {rc_err})"
                );
            }
        } else {
            println!("cargo:warning=No se pudo incrustar el icono del ejecutable: {gnu_err}");
        }
    }
}

/// En Windows con toolchain `windows-gnu` sin `windres`, usa `rc.exe` del SDK
/// y `cvtres.exe` de MSVC (si están instalados) para generar un objeto COFF
/// compatible con `rust-lld` y `ld`.
fn compile_with_rc_and_cvtres(res: &winresource::WindowsResource) -> io::Result<()> {
    let out_dir =
        PathBuf::from(env::var_os("OUT_DIR").ok_or_else(|| io::Error::other("falta OUT_DIR"))?);
    let manifest_dir = PathBuf::from(
        env::var_os("CARGO_MANIFEST_DIR")
            .ok_or_else(|| io::Error::other("falta CARGO_MANIFEST_DIR"))?,
    );
    let (machine_flag, arch_dir) = match env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("x86_64") => ("/MACHINE:X64", "x64"),
        Ok("x86") => ("/MACHINE:X86", "x86"),
        Ok("aarch64") => ("/MACHINE:ARM64", "arm64"),
        other => {
            return Err(io::Error::other(format!(
                "arquitectura no soportada para cvtres: {other:?}"
            )));
        }
    };

    let rc_exe = find_rc_exe(arch_dir).ok_or_else(|| io::Error::other("no se encontró rc.exe"))?;
    let cvtres_exe =
        find_cvtres_exe(arch_dir).ok_or_else(|| io::Error::other("no se encontró cvtres.exe"))?;

    let rc_path = out_dir.join("main_res.rc");
    let res_path = out_dir.join("main_res.res");
    let obj_path = out_dir.join("main_res.o");
    res.write_resource_file(&rc_path)?;

    let rc_output = Command::new(&rc_exe)
        .current_dir(&manifest_dir)
        .arg("/nologo")
        .arg(format!("/fo{}", res_path.display()))
        .arg(&rc_path)
        .output()?;
    if !rc_output.status.success() {
        return Err(io::Error::other(format!(
            "rc.exe falló: {}{}",
            String::from_utf8_lossy(&rc_output.stdout),
            String::from_utf8_lossy(&rc_output.stderr)
        )));
    }

    let cvt_output = Command::new(&cvtres_exe)
        .arg("/NOLOGO")
        .arg(machine_flag)
        .arg(format!("/OUT:{}", obj_path.display()))
        .arg(&res_path)
        .output()?;
    if !cvt_output.status.success() {
        return Err(io::Error::other(format!(
            "cvtres.exe falló: {}{}",
            String::from_utf8_lossy(&cvt_output.stdout),
            String::from_utf8_lossy(&cvt_output.stderr)
        )));
    }

    println!("cargo:rustc-link-arg-bin=woffices={}", obj_path.display());
    Ok(())
}

fn find_rc_exe(arch_dir: &str) -> Option<PathBuf> {
    if let Some(path) = env::var_os("RC_PATH").map(PathBuf::from)
        && path.is_file()
    {
        return Some(path);
    }
    if let Some(bin) = env::var_os("WindowsSdkVerBinPath").map(PathBuf::from) {
        let candidate = bin.join(arch_dir).join("rc.exe");
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    if let Some(found) = find_in_path("rc.exe") {
        return Some(found);
    }

    let roots = [
        env::var_os("ProgramFiles(x86)").map(PathBuf::from),
        env::var_os("ProgramFiles").map(PathBuf::from),
    ];
    for root in roots.into_iter().flatten() {
        let bin_dir = root.join("Windows Kits").join("10").join("bin");
        let mut versions = sorted_version_dirs(&bin_dir);
        versions.push(bin_dir);
        for dir in versions {
            let candidate = dir.join(arch_dir).join("rc.exe");
            if candidate.is_file() {
                return Some(candidate);
            }
            let x64_fallback = dir.join("x64").join("rc.exe");
            if x64_fallback.is_file() {
                return Some(x64_fallback);
            }
        }
    }
    None
}

fn find_cvtres_exe(arch_dir: &str) -> Option<PathBuf> {
    if let Some(path) = env::var_os("CVTRES_PATH").map(PathBuf::from)
        && path.is_file()
    {
        return Some(path);
    }
    if let Some(found) = find_in_path("cvtres.exe") {
        return Some(found);
    }

    let roots = [
        env::var_os("ProgramFiles").map(PathBuf::from),
        env::var_os("ProgramFiles(x86)").map(PathBuf::from),
    ];
    for root in roots.into_iter().flatten() {
        let vs_root = root.join("Microsoft Visual Studio");
        let Ok(years) = fs::read_dir(vs_root) else {
            continue;
        };
        let mut year_dirs: Vec<PathBuf> = years
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();
        year_dirs.sort_by(|a, b| b.file_name().cmp(&a.file_name()));

        for year in year_dirs {
            let Ok(editions) = fs::read_dir(year) else {
                continue;
            };
            for edition in editions.filter_map(Result::ok) {
                let msvc_root = edition.path().join("VC").join("Tools").join("MSVC");
                for ver in sorted_version_dirs(&msvc_root) {
                    for host in ["HostX64", "Hostx64", "HostX86", "Hostx86"] {
                        let candidate =
                            ver.join("bin").join(host).join(arch_dir).join("cvtres.exe");
                        if candidate.is_file() {
                            return Some(candidate);
                        }
                    }
                }
            }
        }
    }
    None
}

fn find_in_path(exe: &str) -> Option<PathBuf> {
    let paths = env::var_os("PATH")?;
    env::split_paths(&paths)
        .map(|dir| dir.join(exe))
        .find(|candidate| candidate.is_file())
}

fn sorted_version_dirs(parent: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(parent) else {
        return Vec::new();
    };
    let mut dirs: Vec<(Vec<u32>, PathBuf)> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let path = entry.path();
            if !path.is_dir() {
                return None;
            }
            let name = entry.file_name().into_string().ok()?;
            let parts: Option<Vec<u32>> = name.split('.').map(|s| s.parse::<u32>().ok()).collect();
            Some((parts?, path))
        })
        .collect();
    dirs.sort_unstable_by_key(|(parts, _)| Reverse(parts.clone()));
    dirs.into_iter().map(|(_, path)| path).collect()
}
