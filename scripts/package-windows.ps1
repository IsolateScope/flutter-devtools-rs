# Package a Windows isolatescope binary as isolatescope-<version>-windows-x86_64.zip.
# Usage: pwsh scripts/package-windows.ps1 -Binary <path> -Version <v> -OutDir <dir>
param(
    [Parameter(Mandatory = $true)][string]$Binary,
    [Parameter(Mandatory = $true)][string]$Version,
    [Parameter(Mandatory = $true)][string]$OutDir
)

$ErrorActionPreference = 'Stop'

if (-not (Test-Path -LiteralPath $Binary -PathType Leaf)) {
    [Console]::Error.WriteLine("error: binary not found: $Binary")
    exit 1
}

$root = Split-Path -Parent $PSScriptRoot
$name = "isolatescope-$Version-windows-x86_64"

$stage = Join-Path ([System.IO.Path]::GetTempPath()) ([System.IO.Path]::GetRandomFileName())
$pkg = Join-Path $stage $name
New-Item -ItemType Directory -Path $pkg -Force | Out-Null

try {
    Copy-Item -LiteralPath $Binary -Destination (Join-Path $pkg 'isolatescope.exe')
    Copy-Item -LiteralPath (Join-Path $root 'LICENSE') -Destination (Join-Path $pkg 'LICENSE')
    Copy-Item -LiteralPath (Join-Path $root 'packaging/windows/README.txt') -Destination (Join-Path $pkg 'README.txt')

    New-Item -ItemType Directory -Path $OutDir -Force | Out-Null
    $outFull = (Resolve-Path -LiteralPath $OutDir).Path
    $zip = Join-Path $outFull "$name.zip"
    if (Test-Path -LiteralPath $zip) { Remove-Item -LiteralPath $zip -Force }

    # Compress the top folder itself so the archive has a single top-level directory.
    Compress-Archive -LiteralPath $pkg -DestinationPath $zip
    Write-Output $zip
}
finally {
    Remove-Item -LiteralPath $stage -Recurse -Force -ErrorAction SilentlyContinue
}
