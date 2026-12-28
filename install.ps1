<#
  PyPicker installer for Windows (PowerShell)

  Usage:
    irm https://raw.githubusercontent.com/<owner>/pypicker/main/install.ps1 | iex

  Parameters:
    -InstallDir    where pp.exe goes                 (default: %LOCALAPPDATA%\pypicker\bin)
    -Root          versions/envs/current root        (default: InstallDir)
    -Cache         download cache                    (default: %LOCALAPPDATA%\pypicker\cache)
    -ConfigPath    config.json path                  (default: %APPDATA%\pypicker\config.json)
    -Version       release tag or "latest"           (default: latest)
    -NoPrompt      non-interactive: use defaults/parameters without asking
    -NoModifyPath  do not touch the user PATH
    -NoInit        skip `pp init`

  Interactive mode:
    When stdin is a terminal and -NoPrompt is not given, the installer asks for the
    four locations above (Enter keeps the default). Non-default Root / Cache /
    ConfigPath values are persisted as user environment variables:
      PYPICKER_ROOT, PYPICKER_CACHE, PYPICKER_CONFIG
    (PYPICKER_ROOT is only written when Root differs from InstallDir, because
    InstallDir is the built-in default for Root.)

  Notes:
    - Requires Windows 10 1803+ (PowerShell 5.1+ and built-in tar.exe).
    - The repository owner placeholder `<owner>` must be replaced before release.
#>
param(
    [string]$InstallDir = '',
    [string]$Root = '',
    [string]$Cache = '',
    [string]$ConfigPath = '',
    [string]$Version = 'latest',
    [switch]$NoPrompt,
    [switch]$NoModifyPath,
    [switch]$NoInit
)

$ErrorActionPreference = 'Stop'

$Repo = '<owner>/pypicker'  # TODO: replace with the real GitHub owner before publishing
$Asset = 'pypicker-x86_64-pc-windows-msvc.tar.gz'

$defaultInstallDir = Join-Path $env:LOCALAPPDATA 'pypicker\bin'
$defaultCache = Join-Path $env:LOCALAPPDATA 'pypicker\cache'
$defaultConfig = Join-Path $env:APPDATA 'pypicker\config.json'

if ([string]::IsNullOrWhiteSpace($InstallDir)) { $InstallDir = $defaultInstallDir }
if ([string]::IsNullOrWhiteSpace($Root)) { $Root = $InstallDir }
if ([string]::IsNullOrWhiteSpace($Cache)) { $Cache = $defaultCache }
if ([string]::IsNullOrWhiteSpace($ConfigPath)) { $ConfigPath = $defaultConfig }

# Interactive location wizard (skipped in non-interactive shells or with -NoPrompt)
$interactive = (-not $NoPrompt) -and (-not [Console]::IsInputRedirected)
if ($interactive) {
    Write-Host ''
    Write-Host 'PyPicker 安装位置设置（直接回车使用默认值）'
    Write-Host '  程序本体 InstallDir；版本库/系统环境/current 在 Root；下载缓存在 Cache；配置写 ConfigPath。'
    Write-Host '  非默认的 Root / Cache / ConfigPath 会写入用户环境变量 PYPICKER_ROOT / PYPICKER_CACHE / PYPICKER_CONFIG。'
    Write-Host ''
    $ans = Read-Host "程序安装目录 InstallDir [$defaultInstallDir]"
    if (-not [string]::IsNullOrWhiteSpace($ans)) { $InstallDir = $ans.Trim() }

    $ans = Read-Host "版本库根目录 Root（versions/envs/current）[$InstallDir]"
    if (-not [string]::IsNullOrWhiteSpace($ans)) { $Root = $ans.Trim() } else { $Root = $InstallDir }

    $ans = Read-Host "下载缓存目录 Cache [$defaultCache]"
    if (-not [string]::IsNullOrWhiteSpace($ans)) { $Cache = $ans.Trim() } else { $Cache = $defaultCache }

    $ans = Read-Host "配置文件 ConfigPath [$defaultConfig]"
    if (-not [string]::IsNullOrWhiteSpace($ans)) { $ConfigPath = $ans.Trim() } else { $ConfigPath = $defaultConfig }
}

# Resolve the release asset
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

# Download + verify
Write-Host "Downloading $Asset ($Version) ..."
$tmpArchive = Join-Path $env:TEMP "pypicker-$Version.tar.gz"
Invoke-WebRequest -Uri $DownloadUrl -OutFile $tmpArchive -Headers @{ 'User-Agent' = 'pypicker-installer' }

if ($ExpectedSha) {
    $actual = (Get-FileHash -LiteralPath $tmpArchive -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($actual -ne $ExpectedSha.ToLowerInvariant()) {
        Remove-Item -LiteralPath $tmpArchive -Force
        throw "SHA256 mismatch: expected $ExpectedSha, got $actual"
    }
    Write-Host 'SHA256 verified'
}

# Extract
if (-not (Test-Path -LiteralPath $InstallDir)) {
    New-Item -ItemType Directory -Path $InstallDir -Force | Out-Null
}
& tar.exe -xzf $tmpArchive -C $InstallDir
if ($LASTEXITCODE -ne 0) { throw "tar.exe failed with exit code $LASTEXITCODE" }
Remove-Item -LiteralPath $tmpArchive -Force

$pp = Join-Path $InstallDir 'pp.exe'
if (-not (Test-Path -LiteralPath $pp)) { throw "pp.exe not found in archive" }
Write-Host "Installed: $pp"

# User PATH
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

# Persist non-default locations as user environment variables
$envWritten = @()
if ($Root.TrimEnd('\') -ine $InstallDir.TrimEnd('\')) {
    [Environment]::SetEnvironmentVariable('PYPICKER_ROOT', $Root, 'User')
    $env:PYPICKER_ROOT = $Root
    $envWritten += "PYPICKER_ROOT=$Root"
}
if ($Cache.TrimEnd('\') -ine $defaultCache.TrimEnd('\')) {
    [Environment]::SetEnvironmentVariable('PYPICKER_CACHE', $Cache, 'User')
    $env:PYPICKER_CACHE = $Cache
    $envWritten += "PYPICKER_CACHE=$Cache"
}
if ($ConfigPath.TrimEnd('\') -ine $defaultConfig.TrimEnd('\')) {
    [Environment]::SetEnvironmentVariable('PYPICKER_CONFIG', $ConfigPath, 'User')
    $env:PYPICKER_CONFIG = $ConfigPath
    $envWritten += "PYPICKER_CONFIG=$ConfigPath"
}
# Make sure pp sees the chosen locations even when they are defaults.
if (-not $env:PYPICKER_ROOT) { $env:PYPICKER_ROOT = $Root }
if (-not $env:PYPICKER_CACHE) { $env:PYPICKER_CACHE = $Cache }
if (-not $env:PYPICKER_CONFIG) { $env:PYPICKER_CONFIG = $ConfigPath }

# First-run configuration
if (-not $NoInit) {
    & $pp init --yes
}

# Summary
Write-Host ''
Write-Host '--- PyPicker 安装完成 / Installed ---'
Write-Host "  程序          : $pp"
Write-Host "  版本库 root   : $Root"
Write-Host "  系统环境 envs : $(Join-Path $Root 'envs')（pp ins 后生成）"
Write-Host "  current 槽位  : $(Join-Path $Root 'current')（pp use 后生成）"
Write-Host "  下载缓存      : $Cache"
Write-Host "  配置文件      : $ConfigPath"
if (-not $NoModifyPath) { Write-Host "  PATH          : $InstallDir（用户 PATH）" }
if ($envWritten.Count -gt 0) {
    Write-Host "  用户环境变量  : $($envWritten -join ' ; ')"
} else {
    Write-Host '  用户环境变量  : 未设置（全部使用默认位置）'
}
Write-Host ''
Write-Host '下一步 / Next: 新开终端后运行 pp rel → pp ins 3.15.3 → pp use 3.15.3'
