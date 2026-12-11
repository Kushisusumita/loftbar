# Builds dist\loftbar-setup.exe from target\release\loftbar.exe with Inno Setup.
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$version = (Select-String -Path "$root\Cargo.toml" -Pattern '^version = "(.+)"' | Select-Object -First 1).Matches.Groups[1].Value
$iscc = Join-Path ${env:ProgramFiles(x86)} 'Inno Setup 6\ISCC.exe'
if (-not (Test-Path $iscc)) {
    choco install innosetup --no-progress -y
    if ($LASTEXITCODE -ne 0) { throw 'Inno Setup could not be installed' }
}
& $iscc "/DAppVersion=$version" "$root\installer\loftbar.iss"
if ($LASTEXITCODE -ne 0) { throw 'the installer did not build' }
Write-Host "built dist\loftbar-setup.exe for version $version"
