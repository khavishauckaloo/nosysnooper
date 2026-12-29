# Forgotten PIN and recovery code. Needs administrator rights: run in a
# PowerShell window opened with "Run as administrator".
#   powershell -ExecutionPolicy Bypass -File reset-pin.ps1 -User NAME
param([Parameter(Mandatory = $true)][string]$User)
$ErrorActionPreference = 'Stop'
$me = [Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()
if (-not $me.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    Write-Error 'Run this from a PowerShell window opened with "Run as administrator".'
}
$sid = ([Security.Principal.NTAccount]$User).Translate([Security.Principal.SecurityIdentifier]).Value
$folder = Join-Path $env:ProgramData 'NosySnooper\reset'
New-Item -ItemType Directory -Force $folder | Out-Null
$file = Join-Path $folder $sid
Remove-Item $file -ErrorAction SilentlyContinue
New-Item -ItemType File $file | Out-Null
# The service only accepts a file that administrators own.
icacls.exe $file /setowner '*S-1-5-32-544' | Out-Null
Write-Output "The PIN for $User will be reset within a few seconds. Open NosySnooper to set a new one."
