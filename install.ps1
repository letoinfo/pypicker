<#
  PyPicker installer for Windows (PowerShell)

  Usage:
    irm https://raw.githubusercontent.com/<owner>/pypicker/main/install.ps1 | iex

  Options:
    -InstallDir   target directory            (default: %LOCALAPPDATA%\pypicker\bin)
    -Version      release tag or "latest"     (default: latest)
    -NoAlias      do not create pp.exe
    -NoModifyPath do not touch the user PATH

  The script:
    1. Downloads pypicker-x86_64-pc-windows-msvc.zip from GitHub Releases.
    2. Extracts pyp.exe (and pp.exe) into $InstallDir.
    3. Adds $InstallDir to the user PATH (unless -NoModifyPath).
    4. Runs `pyp init` for the first-run configuration (skip with -NoInit).

  Notes:
    - Requires Windows 10+ (PowerShell 5.1+).
    - The repository owner placeholder `<owner>` must be replaced before release.
#>
param(
    [string]$InstallDir = (Join-Path $env:LOCALAPPDATA 'pypicker\bin'),
    [string]$Version = 'latest',
    [switch]$NoAlias,
    [switch]$NoModifyPath,
    [switch]$NoInit
)

$ErrorActionPreference = 'Stop'

$Repo = '<owner>/pypicker'  # TODO: replace with the real GitHub owner before publishing
$Asset = 'pypicker-x86_64-pc-windows-msvc.zip'

if ($Version -eq 'latest') {
    $ApiUrl = "https://api.github.com/repos/$Repo/releases/latest"
    Write-Host "Resolving latest release of $Repo ..."
    $release = Invoke-RestMethod -Uri $ApiUrl -Headers @{ 'User-Agent' = 'pypicker-installer' }
    $Version = $release.tag_name
    $assetInfo = $release.assets | Where-Object { $_.name -eq $Asset } | Select-Object -First 1
    if (-not $assetInfo) { throw "Asset $Asset not found in release $Version" }
    $DownloadUrl = $assetInfo.browser_download_url
    $ExpectedSha = ($assetInfo.digest -replace '^sha256:', '')
} else {
    $DownloadUrl = "https://github.com/$Repo/releases/download/$Version/$Asset"
    $ExpectedSha = $null
}

Write-Host "Downloading $Asset ($Version) ..."
$tmpZip = Join-Path $env:TEMP "pypicker-$Version.zip"
Invoke-WebRequest -Uri $DownloadUrl -OutFile $tmpZip -Headers @{ 'User-Agent' = 'pypicker-installer' }

if ($ExpectedSha) {
    $actual = (Get-FileHash -LiteralPath $tmpZip -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($actual -ne $ExpectedSha.ToLowerInvariant()) {
        Remove-Item -LiteralPath $tmpZip -Force
        throw "SHA256 mismatch: expected $ExpectedSha, got $actual"
    }
    Write-Host 'SHA256 verified'
}

if (-not (Test-Path -LiteralPath $InstallDir)) {
    New-Item -ItemType Directory -Path $InstallDir -Force | Out-Null
}
Expand-Archive -LiteralPath $tmpZip -DestinationPath $InstallDir -Force
Remove-Item -LiteralPath $tmpZip -Force

$pyp = Join-Path $InstallDir 'pyp.exe'
if (-not (Test-Path -LiteralPath $pyp)) { throw "pyp.exe not found in archive" }
if (-not $NoAlias) {
    Copy-Item -LiteralPath $pyp -Destination (Join-Path $InstallDir 'pp.exe') -Force
}
Write-Host "Installed: $pyp"

if (-not $NoModifyPath) {
    $userPath = [Environment]::GetEnvironmentVariable('PATH', 'User')
    $parts = @($userPath -split ';' | Where-Object { $_ -ne '' })
    $already = $parts | Where-Object { $_.TrimEnd('\') -ieq $InstallDir.TrimEnd('\') }
    if (-not $already) {
        [Environment]::SetEnvironmentVariable('PATH', (($parts + $InstallDir) -join ';'), 'User')
        $env:PATH = "$($env:PATH);$InstallDir"
        Write-Host "Added to user PATH: $InstallDir"
    }
}

if (-not $NoInit) {
    & $pyp init
}

Write-Host ''
Write-Host 'Done. Open a new terminal and run: pyp rel'
