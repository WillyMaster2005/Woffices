# Compilación release reproducible en Windows. En toolchains windows-gnu sin
# `as` funcional compila el shim de dlltool y usa rust-lld como linker; en
# windows-msvc (p. ej. GitHub Actions) compila directamente con el toolchain nativo.

$ErrorActionPreference = "Stop"

$project = Split-Path -Parent $MyInvocation.MyCommand.Path
$dist = Join-Path $project "dist"
New-Item -ItemType Directory -Force -Path $dist | Out-Null

$hostTriple = (rustc -vV | Select-String '^host:\s*(\S+)' | ForEach-Object { $_.Matches[0].Groups[1].Value })
if ($LASTEXITCODE -ne 0 -or -not $hostTriple) { throw "No se pudo determinar el target host de Rust" }

if ($hostTriple -like "*windows-gnu*") {
    $shimDir = Join-Path $project "tools\.shimbin"
    $shim = Join-Path $shimDir "dlltool.exe"
    New-Item -ItemType Directory -Force -Path $shimDir | Out-Null

    rustc (Join-Path $project "tools\dlltool_shim.rs") -o $shim
    if ($LASTEXITCODE -ne 0) { throw "No se pudo compilar el shim de dlltool" }

    $sysroot = (rustc --print sysroot).Trim()
    if ($LASTEXITCODE -ne 0) { throw "No se pudo obtener el sysroot de Rust" }
    $lld = Join-Path $sysroot "lib\rustlib\x86_64-pc-windows-gnu\bin\rust-lld.exe"

    $env:RUSTC_BOOTSTRAP = "1"
    $env:DLLTOOL_SHIM_SYSROOT = $sysroot
    $env:RUSTFLAGS = "-Zunstable-options -C dlltool=$shim -C linker-flavor=gnu-lld -C linker=$lld"
}

$env:CARGO_TARGET_DIR = Join-Path $project "target-release"

Push-Location $project
try {
    cargo build --release -p woffices --features embedded-pdfium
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
