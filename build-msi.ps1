# Genera el instalador MSI de Windows de Woffices Docs usando WiX v4/v5 (vía dotnet).
# Uso:
#   .\build-msi.ps1
#   .\build-msi.ps1 -BuildRelease   # compila dist\woffices.exe antes

param(
    [switch]$BuildRelease
)

$ErrorActionPreference = "Stop"
$project = Split-Path -Parent $MyInvocation.MyCommand.Path
$wxs = Join-Path $project "installer\woffices-docs.wxs"
$exe = Join-Path $project "dist\woffices.exe"
$pdfium = Join-Path $project "dist\pdfium.dll"
$dist = Join-Path $project "dist"

if ($BuildRelease -or -not (Test-Path $exe) -or -not (Test-Path $pdfium)) {
    & (Join-Path $project "build-release.ps1")
}

$cargoToml = Get-Content (Join-Path $project "Cargo.toml") -Raw
$match = [regex]::Match($cargoToml, '(?ms)^\[workspace\.package\].*?^version\s*=\s*"([^"]+)"')
if (-not $match.Success) {
    throw "No se encontró [workspace.package].version en Cargo.toml"
}
$version = $match.Groups[1].Value

$wix = Get-Command "wix" -ErrorAction SilentlyContinue
if (-not $wix) {
    Write-Host "No se encontró WiX CLI ('wix')." -ForegroundColor Yellow
    Write-Host "Instálalo con:  dotnet tool install --global wix"
    Write-Host "Luego vuelve a ejecutar:  .\build-msi.ps1"
    exit 1
}

New-Item -ItemType Directory -Force -Path $dist | Out-Null
$out = Join-Path $dist "WofficesDocs-$version-x64.msi"

Push-Location (Join-Path $project "installer")
try {
    & $wix.Source build $wxs -arch x64 -ext WixToolset.UI.wixext -culture es-ES -d "AppVersion=$version" -o $out
    if ($LASTEXITCODE -ne 0) {
        throw "wix build falló (exit=$LASTEXITCODE)"
    }
} finally {
    Pop-Location
}

Write-Host "Instalador MSI listo: $out"
