# Removes NosySnooper and reports each step. The app runs this after it has
# checked the PIN. Add -DeleteData to erase incidents and photos.
param([switch]$DeleteData, [switch]$FromApp)
$ErrorActionPreference = 'Stop'
function Step($text) { Write-Output "- $text" }

$folder = Split-Path -Parent $MyInvocation.MyCommand.Path
$run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$data = Join-Path $env:LOCALAPPDATA 'NosySnooper'

Step 'Uninstall started.'
Step 'Stopping the background service'
Stop-Process -Name nosysnooperd -Force -ErrorAction SilentlyContinue
foreach ($name in 'NosySnooper', 'NosySnooperTray') {
    Remove-ItemProperty -Path $run -Name $name -ErrorAction SilentlyContinue
}
Remove-Item 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\NosySnooper' -Recurse -ErrorAction SilentlyContinue
Remove-Item 'HKCU:\Software\Classes\AppUserModelId\NosySnooper' -Recurse -ErrorAction SilentlyContinue
foreach ($place in [Environment]::GetFolderPath('Programs'), [Environment]::GetFolderPath('Desktop')) {
    Remove-Item (Join-Path $place 'NosySnooper.lnk') -ErrorAction SilentlyContinue
}
Step 'Removed the shortcuts and the start at sign-in'
if ($DeleteData) {
    Start-Sleep -Milliseconds 500
    Remove-Item $data -Recurse -Force -ErrorAction SilentlyContinue
    Step "Removed $data"
} else {
    Step "Kept your incidents and photos in $data"
}
# The app is still open and its files are in use, so the program folder goes
# once it has closed.
$quoted = $folder.Replace("'", "''")
$later = "Wait-Process -Name nosysnooper-desktop -ErrorAction SilentlyContinue; Start-Sleep 1; Remove-Item -LiteralPath '$quoted' -Recurse -Force"
Start-Process powershell.exe -WindowStyle Hidden -ArgumentList '-NoProfile', '-Command', "`"$later`""
Step 'Finished. NosySnooper is removed when you close this window.'
