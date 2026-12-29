# Genera el instalador de Windows de Woffices Docs usando Inno Setup 6.
# Uso:
#   .\build-installer.ps1
#   .\build-installer.ps1 -BuildRelease   # compila dist\woffices.exe antes

param(
    [switch]$BuildRelease
)

$ErrorActionPreference = "Stop"
$project = Split-Path -Parent $MyInvocation.MyCommand.Path
$iss = Join-Path $project "installer\woffices-docs.iss"
$exe = Join-Path $project "dist\woffices.exe"
$pdfium = Join-Path $project "dist\pdfium.dll"

if ($BuildRelease -or -not (Test-Path $exe) -or -not (Test-Path $pdfium)) {
    & (Join-Path $project "build-release.ps1")
}

$cargoToml = Get-Content (Join-Path $project "Cargo.toml") -Raw
$match = [regex]::Match($cargoToml, '(?ms)^\[workspace\.package\].*?^version\s*=\s*"([^"]+)"')
if (-not $match.Success) {
    throw "No se encontró [workspace.package].version en Cargo.toml"
}
$version = $match.Groups[1].Value

$isccCandidates = @(
    (Get-Command "iscc" -ErrorAction SilentlyContinue | ForEach-Object { $_.Source }),
    "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
    "${env:ProgramFiles}\Inno Setup 6\ISCC.exe",
    "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe"
)
$iscc = $isccCandidates | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1

if (-not $iscc) {
    Write-Host "No se encontró Inno Setup 6 (ISCC.exe)." -ForegroundColor Yellow
    Write-Host "Instálalo con:  winget install JRSoftware.InnoSetup"
    Write-Host "Luego vuelve a ejecutar:  .\build-installer.ps1"
    exit 1
}

& $iscc "/DAppVersion=$version" $iss
if ($LASTEXITCODE -ne 0) {
    throw "ISCC.exe falló (exit=$LASTEXITCODE)"
}

$out = Join-Path $project "dist\WofficesDocs-$version-x64-setup.exe"
Write-Host "Instalador listo: $out"
