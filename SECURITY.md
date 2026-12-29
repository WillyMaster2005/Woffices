# Security Policy

## Supported Versions

| Version | Supported |
| :--- | :---: |
| `0.14.x` | Yes |
| `< 0.14.0` | No |

Woffices Docs is currently in **beta**. Only the latest minor release receives security and bug fixes.

## Reporting a Vulnerability

Please **do not** open a public GitHub issue for suspected security vulnerabilities.

Instead, report privately using **GitHub Security Advisories** on this repository (`Security → Advisories → Report a vulnerability`), including:
- Affected version and artifact (`ZIP`, `MSI`, or standalone `woffices.exe`)
- Steps to reproduce (and a minimal sample PDF if the issue is parser/renderer related)
- Expected vs. actual impact

Because Woffices Docs is strictly **local-first** (no accounts, no cloud, no telemetry, no network sockets), please also note any path or privacy leak in logs, `--diagnose`, or crash reports.

## Code Signing Policy

> **Current status:** Release binaries are currently **unsigned** and published with **SHA-256** checksums (`.sha256`). Authenticode signing is configured as an opt-in step in `.github/workflows/release.yml` and is planned for `1.0` (e.g., via SignPath Foundation or a CA-issued certificate).

- **Build origin:** Official releases are built solely from tagged commits (`v*`) on GitHub Actions (`WillyMaster2005/Woffices/.github/workflows/release.yml`).
- **Signing workflow:** Once a signing certificate (or SignPath Foundation) is configured, the release pipeline signs `woffices.exe` before packaging the `MSI` and portable `ZIP`, then signs the `MSI` installer and generates RFC 3161 SHA-256 timestamps and `.sha256` checksums.
- **Integrity verification today:** Download only from [GitHub Releases](https://github.com/WillyMaster2005/Woffices/releases) and verify the matching `.sha256` file:

  ```powershell
  Get-FileHash .\WofficesDocs-0.14.0-x64.zip -Algorithm SHA256
  ```

- **Isolation & safety:** PDFium runs inside an isolated child process so malformed PDFs cannot bring down the main application or corrupt the catalog. All `unsafe` code is confined to `crates/woffices-pdf` and audited with `// SAFETY:` invariants.
- **No network or telemetry:** `cargo-deny` runs in CI to audit third-party licenses, and diagnostics (`--diagnose`) redact user home paths (`<home>`).

## Team Roles

- **Authors / Maintainers / Reviewers:** Repository owner (`@WillyMaster2005`)
