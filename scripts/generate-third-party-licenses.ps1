# Regenera THIRD_PARTY_LICENSES.md desde cargo metadata, licenses/ y assets/fonts/*-OFL.txt.
# Uso:
#   .\scripts\generate-third-party-licenses.ps1

$ErrorActionPreference = "Stop"
$project = Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path)

Push-Location $project
try {
    $metaJson = cargo metadata --format-version 1 --filter-platform x86_64-pc-windows-gnu
    if ($LASTEXITCODE -ne 0) {
        throw "cargo metadata falló (exit=$LASTEXITCODE)"
    }
    $meta = $metaJson | ConvertFrom-Json
    $crates = $meta.packages | Where-Object { $_.source -ne $null } | Sort-Object name, version
    $nativeFiles = Get-ChildItem -Path (Join-Path $project "licenses") -File | Sort-Object Name
    $oflFiles = Get-ChildItem -Path (Join-Path $project "assets\fonts") -Filter "*-OFL.txt" | Sort-Object Name

    $sb = [System.Text.StringBuilder]::new()
    [void]$sb.Append("# Licencias de terceros — Woffices Docs`n`n")
    [void]$sb.Append("Este documento enumera los componentes de terceros incluidos o enlazados en las compilaciones de Windows x64 de **Woffices Docs**. Los textos completos de las licencias nativas y de fuentes se distribuyen en ``licenses/`` y ``licenses/fonts/`` junto a la instalación (en el repositorio, las fuentes OFL viven en ``assets/fonts/``).`n`n")
    [void]$sb.Append("Generado a partir de ``cargo metadata --format-version 1 --filter-platform x86_64-pc-windows-gnu``.`n`n")

    [void]$sb.Append("## 1. PDFium y librerías nativas embebidas`n`n")
    [void]$sb.Append("``pdfium.dll`` se distribuye compilado desde ``bblanchon/pdfium-binaries`` (BSD-3-Clause para PDFium; MIT para los scripts de empaquetado de ``pdfium-binaries``). Incluye avisos de las siguientes licencias en ``licenses/``:`n`n")
    [void]$sb.Append("| Archivo | Componente / nota |`n| :--- | :--- |`n")
    foreach ($f in $nativeFiles) {
        [void]$sb.Append("| ``licenses/$($f.Name)`` | Incluido junto a PDFium |`n")
    }
    [void]$sb.Append("`n")

    [void]$sb.Append("## 2. Fuentes tipográficas embebidas (SIL OFL 1.1)`n`n")
    [void]$sb.Append("Todas las fuentes siguientes se embeben **sin modificar** bajo **SIL Open Font License 1.1**. En el caso de fuentes con *Reserved Font Name* (p. ej. Lora y Merriweather), no deben renombrarse ni redistribuirse modificadas bajo ese nombre reservado.`n`n")
    [void]$sb.Append("| Familia | Licencia | Aviso de copyright |`n| :--- | :--- | :--- |`n")
    foreach ($f in $oflFiles) {
        $line = (Get-Content $f.FullName | Where-Object { $_ -match '^Copyright' } | Select-Object -First 1)
        if (-not $line) { $line = "Ver archivo $($f.Name)" }
        $line = $line.Replace('|', '\|').Trim()
        $family = $f.BaseName -replace '-OFL$', ''
        [void]$sb.Append("| $family | ``licenses/fonts/$($f.Name)`` (SIL OFL 1.1) | $line |`n")
    }
    [void]$sb.Append("`n")

    [void]$sb.Append("## 3. Iconos`n`n")
    [void]$sb.Append("- **Phosphor Icons** (peso Regular) vía ``egui-phosphor`` — Licencia **MIT / Apache-2.0**.`n`n")

    [void]$sb.Append("## 4. Dependencias de Rust ($($crates.Count) crates en Windows x64)`n`n")
    [void]$sb.Append("Para dependencias con licencia dual o múltiple (p. ej. ``MIT OR Apache-2.0``, ``BSD-3-Clause OR Apache-2.0``, ``Apache-2.0 / MIT / MPL-2.0`` o ``MIT OR Apache-2.0 OR Zlib``), Woffices Docs opta por la opción permisiva compatible con MIT (``MIT``, ``Apache-2.0``, ``BSD-3-Clause``, ``CC0-1.0``, ``ISC``, ``Zlib``, ``BSL-1.0``, ``Unicode-3.0`` o ``OFL-1.1``).`n`n")
    [void]$sb.Append("| Crate | Versión | Licencia | Repositorio |`n| :--- | :--- | :--- | :--- |`n")
    foreach ($c in $crates) {
        $lic = if ($c.license) { $c.license } else { "ver license-file" }
        $repo = if ($c.repository) { $c.repository } else { "—" }
        [void]$sb.Append("| $($c.name) | $($c.version) | ``$lic`` | $repo |`n")
    }

    $out = Join-Path $project "THIRD_PARTY_LICENSES.md"
    [System.IO.File]::WriteAllText($out, $sb.ToString(), [System.Text.UTF8Encoding]::new($false))
    Write-Host "Actualizado $out ($($nativeFiles.Count) nativos, $($oflFiles.Count) OFL, $($crates.Count) crates)"
} finally {
    Pop-Location
}
