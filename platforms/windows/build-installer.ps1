<#
.SYNOPSIS
Builds a versioned, ISO-dated Windows installer for Ecclesia Vanity in `dist/`.

.DESCRIPTION
Uses Option A SemVer + ISO-8601 release date naming:
    dist\EcclesiaVanity-v<semver>-<YYYY-MM-DD>-win-x64.exe

If an installer with that exact SemVer and date already exists in `dist/` (for example during
multiple local test builds on the same day), appends an incrementing build suffix `.2`, `.3`, ...
and refuses to overwrite existing archived installers.

.PARAMETER Date
ISO-8601 release date stamp in `yyyy-MM-dd` format (default: `$env:ECCLESIA_RELEASE_DATE` or today's UTC date).

.PARAMETER OutDir
Output directory for archived installers (default: `dist`).

.PARAMETER BuildSuffix
Optional explicit same-day build suffix (`0` = omit suffix unless filename already exists).

.PARAMETER IsccPath
Optional path to Inno Setup 6 `ISCC.exe`. Auto-detected when omitted.
#>
[CmdletBinding()]
param(
    [string] $Date = '',
    [string] $OutDir = 'dist',
    [int] $BuildSuffix = 0,
    [string] $IsccPath = ''
)

$ErrorActionPreference = 'Stop'

$root = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
Push-Location $root
try {
    $versionMatch = Select-String -Path (Join-Path $root 'Cargo.toml') -Pattern '^\s*version\s*=\s*"(\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?)"' | Select-Object -First 1
    if (-not $versionMatch) {
        throw 'Could not parse SemVer workspace version from Cargo.toml'
    }
    $version = $versionMatch.Matches[0].Groups[1].Value

    if ($version -match '^(\d+\.\d+\.\d+)') {
        $numericVersion = "$($Matches[1]).0"
    } else {
        $numericVersion = '0.1.0.0'
    }

    if (-not $Date) {
        if ($env:ECCLESIA_RELEASE_DATE -and ($env:ECCLESIA_RELEASE_DATE -match '^\d{4}-\d{2}-\d{2}$')) {
            $Date = $env:ECCLESIA_RELEASE_DATE
        } else {
            $Date = (Get-Date).ToUniversalTime().ToString('yyyy-MM-dd')
        }
    }
    if ($Date -notmatch '^\d{4}-\d{2}-\d{2}$') {
        throw "Invalid -Date '$Date': expected ISO-8601 yyyy-MM-dd (e.g. 2026-12-21)"
    }

    $outAbs = if ([IO.Path]::IsPathRooted($OutDir)) { $OutDir } else { Join-Path $root $OutDir }
    New-Item -ItemType Directory -Force -Path $outAbs | Out-Null

    if ($BuildSuffix -gt 0) {
        $outputBase = "EcclesiaVanity-v$version-$Date.$BuildSuffix-win-x64"
        $targetPath = Join-Path $outAbs "$outputBase.exe"
        if (Test-Path -LiteralPath $targetPath) {
            throw "Refusing to overwrite existing installer: $targetPath"
        }
    } else {
        $outputBase = "EcclesiaVanity-v$version-$Date-win-x64"
        $targetPath = Join-Path $outAbs "$outputBase.exe"
        if (Test-Path -LiteralPath $targetPath) {
            $n = 2
            while (Test-Path -LiteralPath (Join-Path $outAbs "EcclesiaVanity-v$version-$Date.$n-win-x64.exe")) {
                $n++
            }
            $outputBase = "EcclesiaVanity-v$version-$Date.$n-win-x64"
            $targetPath = Join-Path $outAbs "$outputBase.exe"
        }
    }

    $meta = cargo metadata --no-deps --format-version 1 | ConvertFrom-Json
    $relDir = Join-Path $meta.target_directory 'release'
    $appExe = Join-Path $relDir 'ecclesia-vanity.exe'
    $cliExe = Join-Path $relDir 'ecclesia-vanity-cli.exe'
    if (-not (Test-Path -LiteralPath $appExe)) {
        throw "Missing release binary: $appExe (run: cargo xtask build-release)"
    }
    if (-not (Test-Path -LiteralPath $cliExe)) {
        throw "Missing release binary: $cliExe (run: cargo xtask build-release)"
    }

    $stageDir = Join-Path $root 'platforms\windows\dist'
    New-Item -ItemType Directory -Force -Path $stageDir | Out-Null
    Copy-Item -Force $appExe (Join-Path $stageDir 'ecclesia-vanity.exe')
    Copy-Item -Force $cliExe (Join-Path $stageDir 'ecclesia-vanity-cli.exe')

    if (-not $IsccPath) {
        $candidates = @(
            "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe",
            "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
            "$env:ProgramFiles\Inno Setup 6\ISCC.exe"
        )
        $IsccPath = $candidates | Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1
        if (-not $IsccPath) {
            $cmd = Get-Command ISCC.exe -ErrorAction SilentlyContinue
            if ($cmd) { $IsccPath = $cmd.Source }
        }
        if (-not $IsccPath) {
            throw 'Inno Setup 6 (ISCC.exe) not found; install Inno Setup 6 or pass -IsccPath'
        }
    }

    $issFile = Join-Path $root 'platforms\windows\ecclesia-vanity.iss'
    & $IsccPath "/DAppVersion=$version" "/DNumericVersion=$numericVersion" "/DReleaseDate=$Date" "/DOutDir=$outAbs" "/DOutputBase=$outputBase" $issFile
    if ($LASTEXITCODE -ne 0) {
        throw "ISCC.exe failed with exit code $LASTEXITCODE"
    }

    $item = Get-Item -LiteralPath $targetPath
    $hash = (Get-FileHash -Algorithm SHA256 -LiteralPath $targetPath).Hash
    Write-Output ("Installer: {0}" -f $item.FullName)
    Write-Output ("Version:   v{0} ({1})" -f $version, $Date)
    Write-Output ("Size:      {0:N2} MB ({1} bytes)" -f ($item.Length / 1MB), $item.Length)
    Write-Output ("SHA-256:   {0}" -f $hash)
}
finally {
    Pop-Location
}
