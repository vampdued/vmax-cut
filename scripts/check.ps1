<#
.SYNOPSIS
    Deterministic local and CI guardrail for VMAX Cut v3.
    Runs formatting, Clippy, all-target tests (including vmax-cut-shots),
    src/core/ purity check, and FFmpeg FFI locality check.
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
    cargo clippy --all-targets -- -D warnings
    if ($LASTEXITCODE -ne 0) { throw "cargo clippy failed." }

    Write-Host "[3/5] Running unit & binary tests (--all-targets)..." -ForegroundColor Cyan
    # Ensure native runtime DLLs (FFmpeg & libmpv) are discoverable by Windows dynamic linker
    if ($env:FFMPEG_LIBS_DIR -and (Test-Path (Join-Path (Split-Path $env:FFMPEG_LIBS_DIR -Parent) "bin"))) {
        $ffBin = Join-Path (Split-Path $env:FFMPEG_LIBS_DIR -Parent) "bin"
        if ($env:PATH -notlike "*$ffBin*") { $env:PATH = "$ffBin;$env:PATH" }
    } elseif (Test-Path "D:\libs\ffmpeg\bin") {
        if ($env:PATH -notlike "*D:\libs\ffmpeg\bin*") { $env:PATH = "D:\libs\ffmpeg\bin;$env:PATH" }
    }
    if ($env:MPV_LIB_DIR -and (Test-Path $env:MPV_LIB_DIR)) {
        if ($env:PATH -notlike "*$env:MPV_LIB_DIR*") { $env:PATH = "$($env:MPV_LIB_DIR);$env:PATH" }
    } elseif (Test-Path "D:\libs\mpv") {
        if ($env:PATH -notlike "*D:\libs\mpv*") { $env:PATH = "D:\libs\mpv;$env:PATH" }
    }
    cargo test --all-targets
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

    Write-Host "[5/5] Verifying FFmpeg FFI locality (av_util.rs owns RAII structs & EAGAIN)..." -ForegroundColor Cyan
    $ffiViolations = @()
    Get-ChildItem -Path "src\engine" -Filter "*.rs" -Recurse | Where-Object { $_.Name -ne "av_util.rs" } | ForEach-Object {
        $lineNo = 0
        foreach ($line in Get-Content $_.FullName) {
            $lineNo++
            $trimmed = $line.Trim()
            if ($trimmed.StartsWith("//")) { continue }
            if ($trimmed -match "\bffi::EAGAIN\b") {
                $ffiViolations += "$($_.Name):${lineNo}: Use av_util::is_eagain() instead of raw ffi::EAGAIN."
            }
            if ($trimmed -match "^\s*(pub\s+)?struct\s+(InputCtx|OutputCtx|CodecCtx|BsfCtx|AvPkt|AvFrm)\b") {
                $ffiViolations += "$($_.Name):${lineNo}: Duplicate FFmpeg RAII struct belongs in src/engine/av_util.rs."
            }
            if ($trimmed -match "Command::new\(") {
                $ffiViolations += "$($_.Name):${lineNo}: External subprocess spawn found in src/engine/."
            }
        }
    }
    if ($ffiViolations.Count -gt 0) {
        $ffiViolations | ForEach-Object { Write-Error $_ }
        throw "FFmpeg FFI locality violation detected."
    }

    Write-Host "All checks passed." -ForegroundColor Green
} finally {
    Pop-Location
}
