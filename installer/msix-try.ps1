# Signs dist\loftbar.msix with a throwaway certificate, installs it, checks that Windows
# knows the package and its version, then removes it all. Meant for a throwaway machine
# with administrator rights: CI. The package uploaded to the Store is not this one: the
# Store signs its own.
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$version = (Select-String -Path "$root\Cargo.toml" -Pattern '^version = "(.+)"' | Select-Object -First 1).Matches.Groups[1].Value
$package = Join-Path $root 'dist\loftbar-test.msix'
Copy-Item "$root\dist\loftbar.msix" $package -Force

$signtool = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\signtool.exe" |
    Sort-Object { [version]$_.Directory.Parent.Name } | Select-Object -Last 1
$certificate = New-SelfSignedCertificate -Type Custom -Subject 'CN=Loftbar Test' -KeyUsage DigitalSignature `
    -FriendlyName 'Loftbar MSIX test' -CertStoreLocation 'Cert:\CurrentUser\My' `
    -TextExtension @('2.5.29.37={text}1.3.6.1.5.5.7.3.3', '2.5.29.19={text}')
$trusted = $null
try {
    & $signtool.FullName sign /fd SHA256 /sha1 $certificate.Thumbprint $package
    if ($LASTEXITCODE -ne 0) { throw 'the test package could not be signed' }
    $public = Join-Path $env:TEMP 'loftbar-test.cer'
    Export-Certificate -Cert $certificate -FilePath $public | Out-Null
    $trusted = Import-Certificate -FilePath $public -CertStoreLocation 'Cert:\LocalMachine\TrustedPeople'

    Add-AppxPackage -Path $package
    $installed = Get-AppxPackage -Name 'Loftbar.Test'
    if (-not $installed) { throw 'the package was not installed' }
    if ($installed.Version -ne "$version.0") { throw "the installed package is $($installed.Version), not $version.0" }
    if (-not (Test-Path (Join-Path $installed.InstallLocation 'loftbar.exe'))) { throw 'the package holds no loftbar.exe' }
    Write-Host "installed the package $($installed.PackageFullName)"

    Remove-AppxPackage -Package $installed.PackageFullName
    if (Get-AppxPackage -Name 'Loftbar.Test') { throw 'the package was not removed' }
    Write-Host 'removed the package'
} finally {
    if ($trusted) { Remove-Item "Cert:\LocalMachine\TrustedPeople\$($trusted.Thumbprint)" }
    Remove-Item "Cert:\CurrentUser\My\$($certificate.Thumbprint)"
    Remove-Item $package -ErrorAction SilentlyContinue
}
