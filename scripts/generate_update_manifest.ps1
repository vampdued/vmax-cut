<#
.SYNOPSIS
    Generate latest.json and SHA256SUMS.txt in dist/ for GitHub Releases and the in-app updater.
#>
param(
    [string]$DistDir = (Join-Path (Split-Path -Parent $PSScriptRoot) "dist"),
    [string]$Version = "",
    [string]$RepoSlug = "vampdued/vmax-cut",
    [string]$Notes = ""
)

$ErrorActionPreference = "Stop"
$RepoRoot = Split-Path -Parent $PSScriptRoot

if (-not $Version) {
    $CargoToml = Get-Content (Join-Path $RepoRoot "Cargo.toml") -Raw
    if ($CargoToml -notmatch '(?m)^version\s*=\s*"([^"]+)"') {
        throw "Could not read package version from Cargo.toml"
    }
    $Version = $Matches[1]
}

$Tag = "v$Version"
$InstallerName = "VMAXCut-$Tag-win64-setup.exe"
$PortableName = "VMAXCut-$Tag-win64-portable.zip"
$InstallerPath = Join-Path $DistDir $InstallerName
$PortablePath = Join-Path $DistDir $PortableName

if (-not (Test-Path $InstallerPath)) { throw "Installer not found: $InstallerPath" }
if (-not (Test-Path $PortablePath)) { throw "Portable zip not found: $PortablePath" }

$InstHash = (Get-FileHash -Path $InstallerPath -Algorithm SHA256).Hash.ToLowerInvariant()
$InstSize = (Get-Item $InstallerPath).Length
$PortHash = (Get-FileHash -Path $PortablePath -Algorithm SHA256).Hash.ToLowerInvariant()
$PortSize = (Get-Item $PortablePath).Length

if (-not $Notes) {
    $Notes = "VMAX Cut $Tag release."
}

$Manifest = [ordered]@{
    version = $Version
    published_at = (Get-Date).ToUniversalTime().ToString("yyyy-MM-ddTHH:mm:ssZ")
    release_url = "https://github.com/$RepoSlug/releases/tag/$Tag"
    notes = $Notes
    windows_x64_installer = [ordered]@{
        url = "https://github.com/$RepoSlug/releases/download/$Tag/$InstallerName"
        sha256 = $InstHash
        size_bytes = $InstSize
    }
    windows_x64_portable = [ordered]@{
        url = "https://github.com/$RepoSlug/releases/download/$Tag/$PortableName"
        sha256 = $PortHash
        size_bytes = $PortSize
    }
}

$Utf8NoBom = New-Object System.Text.UTF8Encoding($false)
$ManifestPath = Join-Path $DistDir "latest.json"
[System.IO.File]::WriteAllText($ManifestPath, ($Manifest | ConvertTo-Json -Depth 4) + "`n", $Utf8NoBom)

$SumsPath = Join-Path $DistDir "SHA256SUMS.txt"
$SumsBody = (@(
    "$InstHash  $InstallerName",
    "$PortHash  $PortableName"
) -join "`n") + "`n"
[System.IO.File]::WriteAllText($SumsPath, $SumsBody, $Utf8NoBom)

Write-Host "Generated $ManifestPath and $SumsPath" -ForegroundColor Green
