# Compilación release reproducible en Windows cuando la toolchain windows-gnu
# no incluye un `as` funcional. Compila un sustituto de dlltool, usa rust-lld
# como linker y copia el resultado a dist\.

$ErrorActionPreference = "Stop"

$project = Split-Path -Parent $MyInvocation.MyCommand.Path
$shimDir = Join-Path $project "tools\.shimbin"
$shim = Join-Path $shimDir "dlltool.exe"
$dist = Join-Path $project "dist"

New-Item -ItemType Directory -Force -Path $shimDir, $dist | Out-Null

rustc (Join-Path $project "tools\dlltool_shim.rs") -o $shim
if ($LASTEXITCODE -ne 0) { throw "No se pudo compilar el shim de dlltool" }

$sysroot = rustc --print sysroot
if ($LASTEXITCODE -ne 0) { throw "No se pudo obtener el sysroot de Rust" }
$lld = Join-Path $sysroot "lib\rustlib\x86_64-pc-windows-gnu\bin\rust-lld.exe"

$env:RUSTC_BOOTSTRAP = "1"
$env:DLLTOOL_SHIM_SYSROOT = $sysroot
$env:RUSTFLAGS = "-Zunstable-options -C dlltool=$shim -C linker-flavor=gnu-lld -C linker=$lld"
$env:CARGO_TARGET_DIR = Join-Path $project "target-release"

Push-Location $project
try {
    cargo build --release -p woffices
    if ($LASTEXITCODE -ne 0) { throw "cargo build --release falló (exit=$LASTEXITCODE)" }
} finally {
    Pop-Location
}

$exe = Join-Path $env:CARGO_TARGET_DIR "release\woffices.exe"
$pdfium = Join-Path $project "pdfium.dll"
if (-not (Test-Path $pdfium)) { throw "Falta pdfium.dll en la raíz del workspace: $pdfium" }
Copy-Item -Path $exe -Destination (Join-Path $dist "woffices.exe") -Force
Copy-Item -Path $pdfium -Destination (Join-Path $dist "pdfium.dll") -Force
Write-Host "Ejecutable y runtime listos: $(Join-Path $dist 'woffices.exe') (+ pdfium.dll)"
