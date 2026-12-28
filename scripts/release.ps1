#Requires -Version 5.1
<#
  Build and package a PyPicker release archive for Windows.

  Output:
    dist/pypicker-x86_64-pc-windows-msvc.tar.gz        (pp.exe + README.md + LICENSE at archive root)
    dist/pypicker-x86_64-pc-windows-msvc.tar.gz.sha256

  Usage:
    .\scripts\release.ps1
#>
param(
    [string]$OutDir = 'dist'
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Push-Location $root
try {
    & cargo build --release
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed with exit code $LASTEXITCODE" }

    $verLine = Select-String -Path 'Cargo.toml' -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1
    if (-not $verLine) { throw 'cannot read version from Cargo.toml' }
    $version = $verLine.Matches[0].Groups[1].Value

    $triple = 'x86_64-pc-windows-msvc'
    $name = "pypicker-$triple"
    $stage = Join-Path $root "target\stage\$name"
    if (Test-Path -LiteralPath $stage) { Remove-Item -LiteralPath $stage -Recurse -Force }
    New-Item -ItemType Directory -Path $stage -Force | Out-Null

    Copy-Item -LiteralPath 'target\release\pp.exe' -Destination (Join-Path $stage 'pp.exe') -Force
    Copy-Item -LiteralPath 'README.md' -Destination (Join-Path $stage 'README.md') -Force
    Copy-Item -LiteralPath 'LICENSE' -Destination (Join-Path $stage 'LICENSE') -Force

    $outPath = Join-Path $root $OutDir
    if (-not (Test-Path -LiteralPath $outPath)) { New-Item -ItemType Directory -Path $outPath -Force | Out-Null }
    $tar = Join-Path $outPath "$name.tar.gz"

    & tar.exe -czf $tar -C $stage pp.exe README.md LICENSE
    if ($LASTEXITCODE -ne 0) { throw "tar.exe failed with exit code $LASTEXITCODE" }

    $hash = (Get-FileHash -LiteralPath $tar -Algorithm SHA256).Hash.ToLowerInvariant()
    Set-Content -LiteralPath "$tar.sha256" -Value "$hash  $name.tar.gz" -Encoding ascii

    Write-Host "Built: $tar (v$version)"
    Write-Host "SHA256: $hash"
} finally {
    Pop-Location
}
