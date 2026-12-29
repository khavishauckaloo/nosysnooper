# Builds the Windows installer on Windows. Needs Rust, Node and NSIS.
#   powershell -ExecutionPolicy Bypass -File packaging\windows\build.ps1
$ErrorActionPreference = 'Stop'
$root = Resolve-Path "$PSScriptRoot\..\.."
# No named parameter here: cargo's -p would be read as short for it.
function Run {
    $program, $rest = $args
    $rest = @($rest)
    & $program @rest
    if ($LASTEXITCODE -ne 0) { throw "Failed: $args" }
}

Push-Location "$root\apps\desktop"
# npm.cmd, because npm.ps1 misreads arguments passed on by a function.
Run npm.cmd ci --no-fund --no-audit
Run npm.cmd run build
Pop-Location
Push-Location $root
Run cargo build --release -p nosysnooper-daemon -p nosysnooper-cli
Run cargo build --release --manifest-path apps\desktop\src-tauri\Cargo.toml
Pop-Location

# One folder with everything the installer takes.
$out = "$root\dist"
$bin = "$out\windows"
New-Item -ItemType Directory -Force $bin | Out-Null
Copy-Item "$root\target\release\nosysnooperd.exe", "$root\target\release\nosysnooper.exe" $bin
Copy-Item "$root\apps\desktop\src-tauri\target\release\nosysnooper-desktop.exe" $bin
$loader = "$root\apps\desktop\src-tauri\target\release\WebView2Loader.dll"
if (Test-Path $loader) { Copy-Item $loader $bin }

$makensis = (Get-Command makensis -ErrorAction SilentlyContinue).Source
if (-not $makensis) { $makensis = "${env:ProgramFiles(x86)}\NSIS\makensis.exe" }
Run $makensis "/DBIN=$bin" "/DOUT=$out\NosySnooper-setup.exe" "$PSScriptRoot\installer.nsi"
