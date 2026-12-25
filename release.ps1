# Prepara una nueva versión de Woffices Docs desde Conventional Commits.
# Uso:
#   .\release.ps1 -Bump patch -DryRun          # previsualiza sin tocar archivos ni git
#   .\release.ps1 -Bump minor                  # sube Cargo.toml/lock, CHANGELOG, valida, commit y tag
#   .\release.ps1 -Version 0.5.0 -BuildMsi -Push

param(
    [ValidateSet("patch", "minor", "major")]
    [string]$Bump,
    [string]$Version,
    [switch]$SkipChecks,
    [switch]$BuildMsi,
    [switch]$Push,
    [switch]$DryRun
)

$ErrorActionPreference = "Stop"
$project = Split-Path -Parent $MyInvocation.MyCommand.Path
$cargoTomlPath = Join-Path $project "Cargo.toml"
$changelogPath = Join-Path $project "CHANGELOG.md"
$utf8NoBom = New-Object System.Text.UTF8Encoding($false)

if ([bool]$Bump -eq [bool]$Version) {
    throw "Indica exactamente uno de -Bump (patch|minor|major) o -Version X.Y.Z."
}

Push-Location $project
try {
    $branch = (git rev-parse --abbrev-ref HEAD).Trim()
    if ($LASTEXITCODE -ne 0) { throw "No se pudo leer la rama actual de git." }
    if (-not $DryRun -and $branch -ne "main") {
        throw "Debes estar en la rama 'main' para publicar (actual: '$branch')."
    }

    $dirty = git status --porcelain
    if (-not $DryRun -and $dirty) {
        throw "El árbol de trabajo tiene cambios sin commit. Limpia o confirma antes de ejecutar release.ps1."
    }

    $cargoToml = [System.IO.File]::ReadAllText($cargoTomlPath, $utf8NoBom)
    $versionPattern = '(?ms)(^\[workspace\.package\].*?^version\s*=\s*")([^"]+)(")'
    $match = [regex]::Match($cargoToml, $versionPattern)
    if (-not $match.Success) {
        throw "No se encontró [workspace.package].version en Cargo.toml."
    }
    $currentVersion = $match.Groups[2].Value
    if ($currentVersion -notmatch '^(\d+)\.(\d+)\.(\d+)$') {
        throw "La versión actual '$currentVersion' no cumple MAJOR.MINOR.PATCH."
    }
    $major = [int]$Matches[1]
    $minor = [int]$Matches[2]
    $patch = [int]$Matches[3]

    if ($Bump) {
        switch ($Bump) {
            "major" { $major += 1; $minor = 0; $patch = 0 }
            "minor" { $minor += 1; $patch = 0 }
            "patch" { $patch += 1 }
        }
        $nextVersion = "$major.$minor.$patch"
    } else {
        if ($Version -notmatch '^\d+\.\d+\.\d+$') {
            throw "La versión '$Version' debe cumplir MAJOR.MINOR.PATCH (requisito de MSI)."
        }
        $nextVersion = $Version
    }

    $tagName = "v$nextVersion"
    $existingTag = git tag -l $tagName
    if ($existingTag) {
        throw "La etiqueta '$tagName' ya existe."
    }

    $lastTag = git describe --tags --abbrev=0 2>$null
    $range = if ($LASTEXITCODE -eq 0 -and $lastTag) { "$($lastTag.Trim())..HEAD" } else { "HEAD" }
    $rawCommits = git log $range --no-merges --pretty=format:"%h%x09%s"
    if ($LASTEXITCODE -ne 0) { throw "No se pudo leer el historial de git." }

    $added = New-Object System.Collections.Generic.List[string]
    $fixed = New-Object System.Collections.Generic.List[string]
    $style = New-Object System.Collections.Generic.List[string]
    $perf = New-Object System.Collections.Generic.List[string]
    $other = New-Object System.Collections.Generic.List[string]

    foreach ($line in ($rawCommits -split "`r?`n")) {
        if ([string]::IsNullOrWhiteSpace($line)) { continue }
        $parts = $line -split "`t", 2
        if ($parts.Count -lt 2) { continue }
        $hash = $parts[0]
        $subject = $parts[1]
        if ($subject -match '^chore\(release\):') { continue }

        if ($subject -match '^feat(\([^)]+\))?:\s*(.+)$') {
            $added.Add("- $($Matches[2]) (``$hash``)")
        } elseif ($subject -match '^fix(\([^)]+\))?:\s*(.+)$') {
            $fixed.Add("- $($Matches[2]) (``$hash``)")
        } elseif ($subject -match '^style(\([^)]+\))?:\s*(.+)$') {
            $style.Add("- $($Matches[2]) (``$hash``)")
        } elseif ($subject -match '^(perf|refactor)(\([^)]+\))?:\s*(.+)$') {
            $perf.Add("- $($Matches[3]) (``$hash``)")
        } else {
            $other.Add("- $subject (``$hash``)")
        }
    }

    $today = Get-Date -Format "yyyy-MM-dd"
    $section = New-Object System.Text.StringBuilder
    [void]$section.AppendLine("## [$nextVersion] - $today")
    [void]$section.AppendLine()

    $hasEntries = $false
    foreach ($group in @(
        @{ Title = "Añadido"; Items = $added },
        @{ Title = "Corregido"; Items = $fixed },
        @{ Title = "Interfaz y estilo"; Items = $style },
        @{ Title = "Rendimiento y refactor"; Items = $perf },
        @{ Title = "Documentación y mantenimiento"; Items = $other }
    )) {
        if ($group.Items.Count -gt 0) {
            $hasEntries = $true
            [void]$section.AppendLine("### $($group.Title)")
            foreach ($item in $group.Items) {
                [void]$section.AppendLine($item)
            }
            [void]$section.AppendLine()
        }
    }
    if (-not $hasEntries) {
        [void]$section.AppendLine("- Sin cambios registrados desde la etiqueta anterior.")
        [void]$section.AppendLine()
    }

    Write-Host "Versión actual: $currentVersion"
    Write-Host "Nueva versión:  $nextVersion ($tagName)"
    Write-Host "Rango commits:  $range"
    Write-Host ""
    Write-Host "Vista previa de CHANGELOG.md:"
    Write-Host $section.ToString()

    if ($DryRun) {
        Write-Host "[DryRun] No se modificó ningún archivo ni se crearon commits/tags." -ForegroundColor Yellow
        return
    }

    $updatedToml = [regex]::Replace(
        $cargoToml,
        $versionPattern,
        ('${1}' + $nextVersion + '${3}'),
        1
    )
    [System.IO.File]::WriteAllText($cargoTomlPath, $updatedToml, $utf8NoBom)

    if (Test-Path $changelogPath) {
        $existingLog = [System.IO.File]::ReadAllText($changelogPath, $utf8NoBom)
        $markerMatch = [regex]::Match($existingLog, '(?m)^## \[')
        if ($markerMatch.Success) {
            $updatedLog = $existingLog.Insert($markerMatch.Index, $section.ToString())
        } else {
            $updatedLog = $existingLog.TrimEnd() + "`n`n" + $section.ToString()
        }
    } else {
        $updatedLog = "# Changelog`n`n" + $section.ToString()
    }
    [System.IO.File]::WriteAllText($changelogPath, $updatedLog, $utf8NoBom)

    if (-not $SkipChecks) {
        cargo fmt --all --check
        if ($LASTEXITCODE -ne 0) { throw "cargo fmt --all --check falló." }
        cargo clippy --workspace --all-targets -- -D warnings
        if ($LASTEXITCODE -ne 0) { throw "cargo clippy falló." }

        if (-not (Get-Command "dlltool.exe" -ErrorAction SilentlyContinue)) {
            $shim = Join-Path $project "tools\.shimbin\dlltool.exe"
            if (-not (Test-Path $shim)) {
                New-Item -ItemType Directory -Force -Path (Split-Path -Parent $shim) | Out-Null
                rustc (Join-Path $project "tools\dlltool_shim.rs") -o $shim
                if ($LASTEXITCODE -ne 0) { throw "No se pudo compilar tools\dlltool_shim.rs." }
            }
            $sysroot = rustc --print sysroot
            $lld = Join-Path $sysroot "lib\rustlib\x86_64-pc-windows-gnu\bin\rust-lld.exe"
            $env:RUSTC_BOOTSTRAP = "1"
            $env:DLLTOOL_SHIM_SYSROOT = $sysroot
            $env:RUSTFLAGS = "-Zunstable-options -C dlltool=$shim -C linker-flavor=gnu-lld -C linker=$lld"
        }

        cargo test --workspace
        if ($LASTEXITCODE -ne 0) { throw "cargo test --workspace falló." }
    } else {
        cargo metadata --no-deps --format-version 1 | Out-Null
        if ($LASTEXITCODE -ne 0) { throw "No se pudo actualizar Cargo.lock." }
    }

    if ($BuildMsi) {
        $wixTools = Join-Path $env:USERPROFILE ".dotnet\tools"
        if ((Test-Path $wixTools) -and ($env:PATH -notlike "*$wixTools*")) {
            $env:PATH = "$wixTools;$env:PATH"
        }
        & (Join-Path $project "build-msi.ps1") -BuildRelease
        if ($LASTEXITCODE -ne 0) { throw "build-msi.ps1 falló." }
    }

    git add Cargo.toml Cargo.lock CHANGELOG.md
    git commit -m "chore(release): preparar versión $nextVersion"
    if ($LASTEXITCODE -ne 0) { throw "git commit falló." }

    git tag -a $tagName -m "Woffices Docs $nextVersion"
    if ($LASTEXITCODE -ne 0) { throw "git tag falló." }

    if ($Push) {
        git push --follow-tags
        if ($LASTEXITCODE -ne 0) { throw "git push --follow-tags falló." }
    } else {
        Write-Host "Commit y etiqueta $tagName creados localmente. Sube con: git push --follow-tags" -ForegroundColor Green
    }
} finally {
    Pop-Location
}
