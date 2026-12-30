# Verifica las fronteras arquitectónicas del workspace (AGENTS.md §4 y 02-arquitectura.md §4).
# Uso:
#   .\scripts\check-boundaries.ps1

$ErrorActionPreference = "Stop"
$project = Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path)

Push-Location $project
try {
    $metaJson = cargo metadata --no-deps --format-version 1
    if ($LASTEXITCODE -ne 0) {
        throw "cargo metadata falló (exit=$LASTEXITCODE)"
    }
    $meta = $metaJson | ConvertFrom-Json
    $internalNames = $meta.packages.name
    $failures = [System.Collections.Generic.List[string]]::new()

    foreach ($pkg in $meta.packages) {
        $internalDeps = $pkg.dependencies |
            Where-Object { $internalNames -contains $_.name -and $_.kind -ne "dev" } |
            Select-Object -ExpandProperty name -Unique

        switch ($pkg.name) {
            "woffices-core" {
                if ($internalDeps) {
                    $failures.Add("woffices-core no debe tener dependencias internas: $($internalDeps -join ', ')")
                }
            }
            { $_ -in @("woffices-pdf", "woffices-pdf-edit", "woffices-ocr", "woffices-store", "woffices-search", "woffices-import", "woffices-ui") } {
                $invalid = $internalDeps | Where-Object { $_ -ne "woffices-core" }
                if ($invalid) {
                    $failures.Add("$($pkg.name) solo puede depender de woffices-core, pero depende de: $($invalid -join ', ')")
                }
            }
        }
    }

    # Ningún archivo de producción en woffices-core o woffices-ui debe usar std::fs ni std::net.
    foreach ($crate in @("woffices-core", "woffices-ui")) {
        $srcDir = Join-Path $project "crates\$crate\src"
        $files = Get-ChildItem -Path $srcDir -Recurse -Filter *.rs | Where-Object { $_.Name -ne "tests.rs" }
        foreach ($file in $files) {
            $lines = [System.IO.File]::ReadAllLines($file.FullName)
            for ($i = 0; $i -lt $lines.Length; $i++) {
                $line = $lines[$i]
                if ($line -match '^\s*mod tests\s*\{') { break }
                if ($line -match '^\s*//') { continue }
                if ($line -match '\bstd::(fs|net)\b') {
                    $rel = $file.FullName.Replace("$project\", "")
                    $failures.Add("Violación de frontera en ${rel}:$($i + 1): $($line.Trim())")
                }
            }
        }
    }

    # unsafe solo se permite en woffices-pdf.
    $otherFiles = Get-ChildItem -Path (Join-Path $project "apps"), (Join-Path $project "crates") -Recurse -Filter *.rs |
        Where-Object { $_.FullName -notmatch '\\crates\\woffices-pdf\\' -and $_.Name -ne "tests.rs" }
    foreach ($file in $otherFiles) {
        $lines = [System.IO.File]::ReadAllLines($file.FullName)
        for ($i = 0; $i -lt $lines.Length; $i++) {
            $line = $lines[$i]
            if ($line -match '^\s*mod tests\s*\{') { break }
            if ($line -match '^\s*//') { continue }
            if ($line -match '\bunsafe\s*(\{|fn\b|extern\b|impl\b)') {
                $rel = $file.FullName.Replace("$project\", "")
                $failures.Add("Bloque unsafe fuera de woffices-pdf en ${rel}:$($i + 1): $($line.Trim())")
            }
        }
    }

    if ($failures.Count -gt 0) {
        foreach ($f in $failures) { Write-Host "ERROR: $f" -ForegroundColor Red }
        exit 1
    }

    Write-Host "Fronteras arquitectónicas verificadas: OK ($($meta.packages.Count) crates)"
} finally {
    Pop-Location
}
