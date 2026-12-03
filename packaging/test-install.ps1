# Builds a test-signed PearUI MSIX and installs it on THIS PC, to try the Store build before submitting. Run it from an ELEVATED
# PowerShell (the test certificate has to be trusted for the whole machine). Undo with:  -Remove
#
#   powershell -ExecutionPolicy Bypass -File packaging\test-install.ps1 [-SkipNative] [-Remove]
#
# The installer build of PearUI and this one share their settings folder name but not the files, so stop one before starting the other.

param([switch]$Remove, [switch]$SkipNative)

$ErrorActionPreference = 'Stop'
$here    = Split-Path -Parent $MyInvocation.MyCommand.Path
$root    = Split-Path -Parent $here
$subject = 'CN=PearUI Test'
$name    = 'GuruSwarupa.PearUI.Test'

if (-not ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole('Administrator'))
{ throw 'Run this from an elevated (Run as administrator) PowerShell.' }

if ($Remove)
{
    Get-AppxPackage $name | Remove-AppxPackage
    Get-ChildItem Cert:\LocalMachine\TrustedPeople | Where-Object Subject -eq $subject | Remove-Item
    Get-ChildItem Cert:\CurrentUser\My | Where-Object Subject -eq $subject | Remove-Item
    Write-Host 'Removed the test package and certificate.'
    return
}

$cert = Get-ChildItem Cert:\CurrentUser\My | Where-Object { $_.Subject -eq $subject -and $_.NotAfter -gt (Get-Date) } | Select-Object -First 1
if (-not $cert)
{
    $cert = New-SelfSignedCertificate -Type Custom -Subject $subject -KeyUsage DigitalSignature -FriendlyName 'PearUI test' `
        -CertStoreLocation Cert:\CurrentUser\My -TextExtension @('2.5.29.37={text}1.3.6.1.5.5.7.3.3', '2.5.29.19={text}')
}
$pfx = Join-Path $env:TEMP 'pearui-test.pfx'
$pw  = ConvertTo-SecureString 'pearui-test' -AsPlainText -Force
Export-PfxCertificate -Cert $cert -FilePath $pfx -Password $pw | Out-Null
$cer = Join-Path $env:TEMP 'pearui-test.cer'
Export-Certificate -Cert $cert -FilePath $cer | Out-Null
Import-Certificate -FilePath $cer -CertStoreLocation Cert:\LocalMachine\TrustedPeople | Out-Null

$args = @{ IdentityName = $name; Publisher = $subject; PublisherDisplayName = 'PearUI Test'; PfxPath = $pfx; PfxPassword = 'pearui-test' }
if ($SkipNative) { $args.SkipNative = $true }
& (Join-Path $here 'build-msix.ps1') @args

$msix = Get-ChildItem (Join-Path $root 'dist') -Filter 'PearUI-*.msix' | Sort-Object LastWriteTime -Descending | Select-Object -First 1
Get-Process PearUI -ErrorAction SilentlyContinue | Stop-Process -Force   # the installer build, if it is running
Add-AppxPackage -Path $msix.FullName
Write-Host "Installed $($msix.Name). Start it from the Start menu (PearUI). Remove it again with: test-install.ps1 -Remove" -ForegroundColor Green
