<#
.SYNOPSIS
    Build a per-user Windows Inno Setup installer for VMAX Cut v3.
    Bundles vmax-cut.exe + libmpv-2.dll + brand assets + README.md (no ffmpeg/ffprobe, no data/).
.EXAMPLE
    .\build_installer.ps1 -Clean
#>
param(
    [switch]$Clean,
    [switch]$SkipTests,
    [switch]$SkipBuild,
    [string]$MpvLibDir = "D:\libs\mpv",
    [string]$BinSourceDir = "bin",
    [string]$InnoCompilerPath = ""
)

$ErrorActionPreference = "Stop"

$CargoToml = Get-Content (Join-Path $PSScriptRoot "Cargo.toml") -Raw
if ($CargoToml -notmatch '(?m)^version\s*=\s*"([^"]+)"') {
    throw "Could not read package version from Cargo.toml"
}
$Version = $Matches[1]
$CoreVersion = ($Version -split '-', 2)[0]
$Parts = $CoreVersion.Split('.')
while ($Parts.Count -lt 4) { $Parts += '0' }
$NumericVersion = ($Parts[0..3] -join '.')

function Resolve-IsccPath([string]$Explicit) {
    if ($Explicit -and (Test-Path $Explicit)) { return $Explicit }
    $cmd = Get-Command iscc -ErrorAction SilentlyContinue
    if ($cmd) { return $cmd.Source }
    $candidates = @(
        "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
        "$env:ProgramFiles\Inno Setup 6\ISCC.exe",
        "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe"
    )
    foreach ($c in $candidates) {
        if ($c -and (Test-Path $c)) { return $c }
    }
    throw "Inno Setup 6 compiler (ISCC.exe) not found. Install it via: winget install JRSoftware.InnoSetup"
}

$Iscc = Resolve-IsccPath $InnoCompilerPath
$DistRoot = Join-Path $PSScriptRoot "dist"
$StageDir = Join-Path $DistRoot "installer-stage"
$OutputBase = "VMAXCut-v$Version-win64-setup"
$SetupExe = Join-Path $DistRoot "$OutputBase.exe"

if ($Clean -and (Test-Path $StageDir)) {
    Remove-Item -Recurse -Force $StageDir
}
if ($Clean -and (Test-Path $SetupExe)) {
    Remove-Item -Force $SetupExe
}

$env:MPV_LIB_DIR = $MpvLibDir

if (-not $SkipTests -and -not $SkipBuild) {
    Write-Host "[1/4] Running unit tests..." -ForegroundColor Cyan
    cargo test
    if ($LASTEXITCODE -ne 0) { throw "cargo test failed" }
}

if (-not $SkipBuild) {
    Write-Host "[2/4] Building release binary..." -ForegroundColor Cyan
    cargo build --release
    if ($LASTEXITCODE -ne 0) { throw "cargo build --release failed" }
}

Write-Host "[3/4] Staging installer payload at $StageDir..." -ForegroundColor Cyan
if (Test-Path $StageDir) { Remove-Item -Recurse -Force $StageDir }
New-Item -ItemType Directory -Force -Path $StageDir | Out-Null
New-Item -ItemType Directory -Force -Path (Join-Path $StageDir "assets\brand") | Out-Null

$ReleaseExe = Join-Path $PSScriptRoot "target\release\vmax-cut.exe"
if (-not (Test-Path $ReleaseExe)) {
    throw "Release binary not found at $ReleaseExe. Run without -SkipBuild first."
}
Copy-Item $ReleaseExe $StageDir -Force
Copy-Item (Join-Path $PSScriptRoot "assets\brand\*") (Join-Path $StageDir "assets\brand\") -Force
Copy-Item (Join-Path $PSScriptRoot "README.md") $StageDir -Force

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

Write-Host "[4/4] Compiling Inno Setup installer ($OutputBase.exe)..." -ForegroundColor Cyan
& $Iscc `
    "/DMyAppVersion=$Version" `
    "/DMyNumericVersion=$NumericVersion" `
    "/DStageDir=$StageDir" `
    "/DOutputDir=$DistRoot" `
    "/DOutputBaseFilename=$OutputBase" `
    (Join-Path $PSScriptRoot "installer\vmax-cut.iss")
if ($LASTEXITCODE -ne 0) { throw "ISCC.exe failed" }

Write-Host "Done! Windows installer ready at: $SetupExe" -ForegroundColor Green
