# Genera el paquete ZIP portable de Woffices Docs para Windows x64.
# Uso:
#   .\build-zip.ps1
#   .\build-zip.ps1 -BuildRelease   # compila dist\woffices.exe antes

param(
    [switch]$BuildRelease
)

$ErrorActionPreference = "Stop"
$project = Split-Path -Parent $MyInvocation.MyCommand.Path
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

$stage = Join-Path $dist "WofficesDocs-$version-x64"
$zip = Join-Path $dist "WofficesDocs-$version-x64.zip"

if (Test-Path $stage) {
    Remove-Item -Recurse -Force $stage
}
if (Test-Path $zip) {
    Remove-Item -Force $zip
}

$licensesOut = Join-Path $stage "licenses"
$fontLicensesOut = Join-Path $licensesOut "fonts"
New-Item -ItemType Directory -Force -Path $stage, $licensesOut, $fontLicensesOut | Out-Null

Copy-Item -Path $exe -Destination (Join-Path $stage "woffices.exe") -Force
Copy-Item -Path $pdfium -Destination (Join-Path $stage "pdfium.dll") -Force
Copy-Item -Path (Join-Path $project "LICENSE") -Destination (Join-Path $stage "LICENSE") -Force
Copy-Item -Path (Join-Path $project "THIRD_PARTY_LICENSES.md") -Destination (Join-Path $stage "THIRD_PARTY_LICENSES.md") -Force
Copy-Item -Path (Join-Path $project "README.md") -Destination (Join-Path $stage "README.md") -Force
Copy-Item -Path (Join-Path $project "README.en.md") -Destination (Join-Path $stage "README.en.md") -Force

Get-ChildItem -Path (Join-Path $project "licenses") -File | ForEach-Object {
    Copy-Item -Path $_.FullName -Destination (Join-Path $licensesOut $_.Name) -Force
}
Get-ChildItem -Path (Join-Path $project "assets\fonts") -Filter "*-OFL.txt" | ForEach-Object {
    Copy-Item -Path $_.FullName -Destination (Join-Path $fontLicensesOut $_.Name) -Force
}

Compress-Archive -Path (Join-Path $stage "*") -DestinationPath $zip -CompressionLevel Optimal
Remove-Item -Recurse -Force $stage

Write-Host "ZIP portable listo: $zip"
