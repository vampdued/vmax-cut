<#
.SYNOPSIS
    Deterministic local and CI guardrail for VMAX Cut v3.
    Runs formatting, Clippy, all-target tests (including vmax-cut-shots),
    src/core/ purity check, and Hybrid CLI engine safety & locality check.
.EXAMPLE
    .\scripts\check.ps1
#>
param(
    [switch]$SkipFmt
)

$ErrorActionPreference = "Stop"
$RepoRoot = Split-Path -Parent $PSScriptRoot
Push-Location $RepoRoot

try {
    if (-not $SkipFmt) {
        Write-Host "[1/5] Checking formatting (cargo fmt)..." -ForegroundColor Cyan
        cargo fmt --all -- --check
        if ($LASTEXITCODE -ne 0) { throw "cargo fmt --check failed. Run 'cargo fmt --all'." }
    }

    Write-Host "[2/5] Running Clippy on all targets..." -ForegroundColor Cyan
    cargo clippy --workspace --all-targets -- -D warnings
    if ($LASTEXITCODE -ne 0) { throw "cargo clippy failed." }

    Write-Host "[3/5] Running unit & binary tests (--all-targets)..." -ForegroundColor Cyan
    cargo test --workspace --all-targets
    if ($LASTEXITCODE -ne 0) { throw "cargo test --all-targets failed." }

    Write-Host "[4/5] Verifying src/core/ purity (no egui, libmpv2, or rsmpeg)..." -ForegroundColor Cyan
    $coreViolations = @()
    Get-ChildItem -Path "src\core" -Filter "*.rs" -Recurse | ForEach-Object {
        $lineNo = 0
        foreach ($line in Get-Content $_.FullName) {
            $lineNo++
            $trimmed = $line.Trim()
            if ($trimmed.StartsWith("//")) { continue }
            if ($trimmed -match "\b(egui|libmpv2|rsmpeg)\b") {
                $coreViolations += "$($_.Name):${lineNo}: $trimmed"
            }
        }
    }
    if ($coreViolations.Count -gt 0) {
        $coreViolations | ForEach-Object { Write-Error $_ }
        throw "src/core/ purity violation detected."
    }

    Write-Host "[5/5] Verifying engine safety & repo-wide CLI subprocess seam (0 unsafe in src/engine/, Command::new only in cli_tools.rs)..." -ForegroundColor Cyan
    $engViolations = @()
    Get-ChildItem -Path "src" -Filter "*.rs" -Recurse | ForEach-Object {
        $inEngine = $_.FullName -match "[\\/]src[\\/]engine[\\/]"
        $lineNo = 0
        foreach ($line in Get-Content $_.FullName) {
            $lineNo++
            $trimmed = $line.Trim()
            if ($trimmed.StartsWith("//")) { continue }
            if ($trimmed -match "\brsmpeg\b") {
                $engViolations += "$($_.Name):${lineNo}: Disallowed rsmpeg reference: $trimmed"
            }
            if ($inEngine -and $trimmed -match "\bunsafe\b") {
                $engViolations += "$($_.Name):${lineNo}: Disallowed unsafe in src/engine/: $trimmed"
            }
            if ($_.Name -ne "cli_tools.rs" -and $trimmed -match "Command::new\(") {
                $engViolations += "$($_.Name):${lineNo}: Subprocess spawning must go through src/engine/cli_tools.rs."
            }
        }
    }
    if ($engViolations.Count -gt 0) {
        $engViolations | ForEach-Object { Write-Error $_ }
        throw "Engine safety/locality violation detected."
    }

    Write-Host "All checks passed." -ForegroundColor Green
} finally {
    Pop-Location
}
