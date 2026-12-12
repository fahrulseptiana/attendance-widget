# Builds the release executable and wraps it in an Inno Setup installer.
#
#   powershell -ExecutionPolicy Bypass -File installer\build.ps1
#
# The setup executable is written to dist\. Requires Inno Setup 6
# (https://jrsoftware.org/isdl.php); the script finds ISCC.exe on its own.

$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
Set-Location $repo

# Single source of truth for the version.
$version = (Select-String -Path (Join-Path $repo 'Cargo.toml') -Pattern '^version\s*=\s*"([^"]+)"').Matches[0].Groups[1].Value
Write-Host "Attendance $version"

Write-Host 'Building the release executable...'
cargo build --release
if ($LASTEXITCODE -ne 0) { throw 'cargo build failed' }

function Find-Iscc {
    $candidates = @(
        "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
        "$env:ProgramFiles\Inno Setup 6\ISCC.exe",
        "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe",
        "$env:LOCALAPPDATA\Programs\Inno Setup\ISCC.exe"
    )
    foreach ($candidate in $candidates) {
        if (Test-Path $candidate) { return $candidate }
    }
    $onPath = Get-Command iscc.exe -ErrorAction SilentlyContinue
    if ($onPath) { return $onPath.Source }
    throw 'ISCC.exe not found. Install Inno Setup 6: winget install JRSoftware.InnoSetup'
}

$iscc = Find-Iscc
Write-Host "Compiling with $iscc"

& $iscc "/DAppVersion=$version" (Join-Path $PSScriptRoot 'attendance.iss')
if ($LASTEXITCODE -ne 0) { throw 'ISCC failed' }

$setup = Get-ChildItem (Join-Path $repo 'dist') -Filter "Attendance-$version-setup.exe" |
    Select-Object -First 1
if (-not $setup) { throw 'setup executable was not produced' }
Write-Host "Ready: $($setup.FullName) ($([math]::Round($setup.Length / 1MB, 1)) MB)"
