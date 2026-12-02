<#
.SYNOPSIS
    Build a portable Windows release of VMAX Cut v3 (Rust).
    Bundles vmax-cut.exe + libmpv-2.dll + a self-contained data/ folder; uses ffmpeg/ffprobe
    (and optional smart-media-cutter) from PATH or an optional sibling bin/ directory.
.EXAMPLE
    .\build_portable.ps1 -Clean
#>
param(
    [switch]$Clean,
    [switch]$SkipTests,
    [string]$MpvLibDir = "D:\libs\mpv",
    [string]$BinSourceDir = "bin"
)

$ErrorActionPreference = "Stop"
$CargoToml = Get-Content (Join-Path $PSScriptRoot "Cargo.toml") -Raw
if ($CargoToml -notmatch '(?m)^version\s*=\s*"([^"]+)"') {
    throw "Could not read package version from Cargo.toml"
}
$Version = $Matches[1]
$DistRoot = Join-Path $PSScriptRoot "dist"
$StageDir = Join-Path $DistRoot "VMAXCut-v$Version-portable"
$ZipPath  = Join-Path $DistRoot "VMAXCut-v$Version-win64-portable.zip"

if ($Clean -and (Test-Path $DistRoot)) {
    Remove-Item -Recurse -Force $DistRoot
}

$env:MPV_LIB_DIR = $MpvLibDir
if (-not $SkipTests) {
    Write-Host "[1/4] Running unit tests..." -ForegroundColor Cyan
    cargo test
    if ($LASTEXITCODE -ne 0) { throw "cargo test failed" }
}

Write-Host "[2/4] Building release binary..." -ForegroundColor Cyan
cargo build --release
if ($LASTEXITCODE -ne 0) { throw "cargo build --release failed" }

Write-Host "[3/4] Staging portable folder at $StageDir..." -ForegroundColor Cyan
New-Item -ItemType Directory -Force -Path $StageDir | Out-Null
New-Item -ItemType Directory -Force -Path (Join-Path $StageDir "data") | Out-Null
New-Item -ItemType Directory -Force -Path (Join-Path $StageDir "assets\brand") | Out-Null

Copy-Item (Join-Path $PSScriptRoot "target\release\vmax-cut.exe") $StageDir -Force
Copy-Item (Join-Path $PSScriptRoot "assets\brand\*") (Join-Path $StageDir "assets\brand\") -Force
Copy-Item (Join-Path $PSScriptRoot "README.md") $StageDir -Force

# Copy libmpv-2.dll from MpvLibDir (direct or nested) or BinSourceDir
$mpvDll = Join-Path $MpvLibDir "libmpv-2.dll"
if (-not (Test-Path $mpvDll) -and (Test-Path $MpvLibDir)) {
    $found = Get-ChildItem -Path $MpvLibDir -Filter "libmpv-2.dll" -Recurse -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($found) { $mpvDll = $found.FullName }
}
if (Test-Path $mpvDll) {
    Copy-Item $mpvDll $StageDir -Force
} elseif (Test-Path (Join-Path $BinSourceDir "libmpv-2.dll")) {
    Copy-Item (Join-Path $BinSourceDir "libmpv-2.dll") $StageDir -Force
} else {
    throw "libmpv-2.dll not found in $MpvLibDir or $BinSourceDir"
}

Write-Host "[4/4] Packaging $ZipPath..." -ForegroundColor Cyan
if (Test-Path $ZipPath) { Remove-Item $ZipPath -Force }
Compress-Archive -Path $StageDir -DestinationPath $ZipPath -CompressionLevel Optimal

Write-Host "Done! Portable release ready at: $ZipPath" -ForegroundColor Green
