<#
.SYNOPSIS
    Build a self-contained portable Windows release of VMAX Cut (Rust).
    Zero external ffmpeg.exe, ffprobe.exe, or smartcut.exe binaries required.
.EXAMPLE
    .\build_portable.ps1 -Clean
#>
param(
    [switch]$Clean,
    [string]$MpvLibDir = "D:\libs\mpv",
    [string]$FfmpegRoot = "D:\libs\ffmpeg",
    [string]$BinSourceDir = "bin"
)

$ErrorActionPreference = "Stop"
$Version = "3.0.0"
$DistRoot = Join-Path $PSScriptRoot "dist"
$StageDir = Join-Path $DistRoot "VMAXCut-v$Version-portable"
$ZipPath  = Join-Path $DistRoot "VMAXCut-v$Version-win64-portable.zip"

if ($Clean -and (Test-Path $DistRoot)) {
    Remove-Item -Recurse -Force $DistRoot
}

# Auto-wire FFmpeg dev headers & import libs for rsmpeg/rusty_ffmpeg if not already in env
if (-not $env:FFMPEG_LIBS_DIR -and (Test-Path (Join-Path $FfmpegRoot "lib"))) {
    $env:FFMPEG_LIBS_DIR = Join-Path $FfmpegRoot "lib"
}
if (-not $env:FFMPEG_INCLUDE_DIR -and (Test-Path (Join-Path $FfmpegRoot "include"))) {
    $env:FFMPEG_INCLUDE_DIR = Join-Path $FfmpegRoot "include"
}
$ffmpegBinDir = Join-Path $FfmpegRoot "bin"
if (Test-Path $ffmpegBinDir) {
    # Ensure FFmpeg runtime DLLs are discoverable during `cargo test`
    $env:PATH = "$ffmpegBinDir;$env:PATH"
}

Write-Host "[1/4] Running unit tests..." -ForegroundColor Cyan
$env:MPV_LIB_DIR = $MpvLibDir
cargo test
if ($LASTEXITCODE -ne 0) { throw "cargo test failed" }

Write-Host "[2/4] Building release binary..." -ForegroundColor Cyan
cargo build --release
if ($LASTEXITCODE -ne 0) { throw "cargo build --release failed" }

Write-Host "[3/4] Staging portable folder at $StageDir..." -ForegroundColor Cyan
New-Item -ItemType Directory -Force -Path $StageDir | Out-Null
New-Item -ItemType Directory -Force -Path (Join-Path $StageDir "assets\brand") | Out-Null

Copy-Item (Join-Path $PSScriptRoot "target\release\vmax-cut.exe") $StageDir -Force
New-Item -ItemType File -Force -Path (Join-Path $StageDir "portable_mode") | Out-Null
Copy-Item (Join-Path $PSScriptRoot "assets\brand\*") (Join-Path $StageDir "assets\brand\") -Force
Copy-Item (Join-Path $PSScriptRoot "README.md") $StageDir -Force

# Copy libmpv-2.dll from MpvLibDir or BinSourceDir
$mpvDll = Join-Path $MpvLibDir "libmpv-2.dll"
if (Test-Path $mpvDll) {
    Copy-Item $mpvDll $StageDir -Force
} elseif (Test-Path (Join-Path $BinSourceDir "libmpv-2.dll")) {
    Copy-Item (Join-Path $BinSourceDir "libmpv-2.dll") $StageDir -Force
}

# Copy FFmpeg shared runtime DLLs next to vmax-cut.exe (powers probe, thumbnails, waveform, SmartCut & all exports)
if (Test-Path $ffmpegBinDir) {
    foreach ($pattern in @("avcodec-*.dll", "avformat-*.dll", "avutil-*.dll", "swresample-*.dll", "swscale-*.dll", "avfilter-*.dll", "avdevice-*.dll", "postproc-*.dll")) {
        Get-ChildItem -Path $ffmpegBinDir -Filter $pattern -ErrorAction SilentlyContinue | ForEach-Object {
            Copy-Item $_.FullName $StageDir -Force
        }
    }
}

Write-Host "[4/4] Packaging $ZipPath..." -ForegroundColor Cyan
if (Test-Path $ZipPath) { Remove-Item $ZipPath -Force }
Compress-Archive -Path $StageDir -DestinationPath $ZipPath -CompressionLevel Optimal

Write-Host "Done! Self-contained portable release ready at: $ZipPath" -ForegroundColor Green
