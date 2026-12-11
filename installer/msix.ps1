# Builds dist\loftbar.msix from target\release\loftbar.exe: the package that is uploaded
# to Microsoft Store. The Store signs it after certification, so it is built unsigned.
#
# The identity is the one Partner Center gives the app (Product management → Product
# identity). Without it the package gets a stand-in identity, good for checking that it
# builds and installs, and refused by the Store.
#
#   ./installer/msix.ps1 -IdentityName 12345Kushisusumita.Loftbar -Publisher 'CN=...' -PublisherDisplayName Kushisusumita
param(
    [string]$IdentityName = $env:MSIX_IDENTITY_NAME,
    [string]$Publisher = $env:MSIX_PUBLISHER,
    [string]$PublisherDisplayName = $env:MSIX_PUBLISHER_DISPLAY_NAME
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$version = (Select-String -Path "$root\Cargo.toml" -Pattern '^version = "(.+)"' | Select-Object -First 1).Matches.Groups[1].Value
if (-not $IdentityName) { $IdentityName = 'Loftbar.Test' }
if (-not $Publisher) { $Publisher = 'CN=Loftbar Test' }
if (-not $PublisherDisplayName) { $PublisherDisplayName = 'Kushisusumita' }

# The SDK tools of the newest Windows Kit on the machine.
function Find-SdkTool([string]$name) {
    $found = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\$name" -ErrorAction SilentlyContinue |
        Sort-Object { [version]$_.Directory.Parent.Name } | Select-Object -Last 1
    if (-not $found) { throw "$name was not found: install the Windows SDK" }
    $found.FullName
}

$layout = Join-Path $root 'target\msix'
if (Test-Path $layout) { Remove-Item $layout -Recurse -Force }
New-Item -ItemType Directory "$layout\Assets" | Out-Null
Copy-Item "$root\target\release\loftbar.exe" $layout

# The Store wants four numbers and the last one 0.
$manifest = Get-Content "$root\installer\msix\AppxManifest.xml" -Raw
$manifest = $manifest.Replace('{IdentityName}', $IdentityName)
$manifest = $manifest.Replace('{PublisherDisplayName}', [System.Security.SecurityElement]::Escape($PublisherDisplayName))
$manifest = $manifest.Replace('{Publisher}', [System.Security.SecurityElement]::Escape($Publisher))
$manifest = $manifest.Replace('{Version}', "$version.0")
Set-Content "$layout\AppxManifest.xml" $manifest -Encoding utf8

# The tiles and the Store logo, drawn from the program's own picture.
Add-Type -AssemblyName System.Drawing
$source = [System.Drawing.Image]::FromFile("$root\crates\app\assets\loftbar.png")
try {
    foreach ($tile in @(@('Square44x44Logo', 44), @('Square150x150Logo', 150), @('StoreLogo', 50))) {
        $size = $tile[1]
        $bitmap = New-Object System.Drawing.Bitmap $size, $size
        $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
        $graphics.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
        $graphics.DrawImage($source, 0, 0, $size, $size)
        $graphics.Dispose()
        $bitmap.Save("$layout\Assets\$($tile[0]).png", [System.Drawing.Imaging.ImageFormat]::Png)
        $bitmap.Dispose()
    }
} finally {
    $source.Dispose()
}

New-Item -ItemType Directory -Force "$root\dist" | Out-Null
$package = Join-Path $root 'dist\loftbar.msix'
& (Find-SdkTool 'makeappx.exe') pack /o /d $layout /p $package
if ($LASTEXITCODE -ne 0) { throw 'the package did not build' }
Write-Host "built dist\loftbar.msix for version $version as $IdentityName"
