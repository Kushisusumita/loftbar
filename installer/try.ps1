# Installs dist\loftbar-setup.exe silently, checks what it left on the machine, then
# uninstalls and checks that nothing is left. Meant for a throwaway machine: CI.
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$version = (Select-String -Path "$root\Cargo.toml" -Pattern '^version = "(.+)"' | Select-Object -First 1).Matches.Groups[1].Value
$app = Join-Path $env:LOCALAPPDATA 'Programs\Loftbar'
$key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\{6F3D9B52-41C7-4E0B-9A5E-2D7C8B1F0A63}_is1'
$shortcut = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs\Loftbar.lnk'
$quiet = '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART'

Start-Process "$root\dist\loftbar-setup.exe" -ArgumentList $quiet -Wait
if (-not (Test-Path "$app\loftbar.exe")) { throw 'the program was not installed' }
if ((Get-Item "$app\loftbar.exe").VersionInfo.FileVersion -ne $version) { throw 'the installed program is not this version' }
if ((Get-ItemProperty $key).DisplayVersion -ne $version) { throw 'the uninstall entry does not name the version' }
if (-not (Test-Path $shortcut)) { throw 'there is no Start menu shortcut' }
Write-Host "installed $version"

# The program itself must answer --quit at once when no copy is running.
$quit = Start-Process "$app\loftbar.exe" -ArgumentList '--quit' -Wait -PassThru
if ($quit.ExitCode -ne 0) { throw '--quit failed' }

Start-Process "$app\unins000.exe" -ArgumentList $quiet -Wait
# The uninstaller hands over to a copy of itself and returns before that one is done.
foreach ($try in 1..60) {
    if (-not (Test-Path "$app\loftbar.exe") -and -not (Test-Path $key) -and -not (Test-Path $shortcut)) { break }
    Start-Sleep -Milliseconds 500
}
if (Test-Path "$app\loftbar.exe") { throw 'the program was not removed' }
if (Test-Path $key) { throw 'the uninstall entry was left behind' }
if (Test-Path $shortcut) { throw 'the Start menu shortcut was left behind' }
Write-Host 'uninstalled cleanly'
