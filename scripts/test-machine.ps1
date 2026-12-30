# Run this from PowerShell as administrator. It makes the sandbox machine from your own Windows image and runs only the samples of this project in it.
# Making it accepts the licence terms of that Windows.
param([string]$Image, [Parameter(Mandatory)][string]$Folder, [string]$Steps = 'look,make,wizard,calls,reset,simulated,real,lure,link,fetch,stop')
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
if (-not ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) { 'Start PowerShell as administrator first.'; exit 1 }
Push-Location $root
try {
    $tools = "$root\target\machine-tools"
    New-Item -ItemType Directory -Force $tools | Out-Null
    & "$PSScriptRoot\probe.ps1" -Sample
    cargo build -p residue-sample --quiet
    if ($LASTEXITCODE) { exit 1 }
    cargo build --release --quiet -p residue-worker -p residue-sandbox
    if ($LASTEXITCODE) { exit 1 }
    Copy-Item target\release\residue-guest.exe, target\release\residue-worker.exe, target\debug\residue-probe64.dll, target\debug\residue-probe32.dll, target\debug\RSTest_Sample.exe, vendor\wintun\wintun.dll $tools -Force
    $env:RSTEST_TOOLS = $tools
    $env:RSTEST_MACHINE_DATA = "$root\target\machine-data"
    $env:RSTEST_IMAGE = $Image
    $env:RSTEST_FOLDER = $Folder
    $env:RSTEST_STEPS = $Steps
    $env:RSTEST_HOME = (Get-NetRoute -DestinationPrefix 0.0.0.0/0 | Where-Object NextHop -ne '0.0.0.0' | Select-Object -First 1).NextHop
    # A copy, so that the tests can be built again meanwhile.
    $built = cmd /c "cargo test --quiet -p residue-sandbox --test machine --no-run --message-format=json 2>nul" | ForEach-Object { ($_ | ConvertFrom-Json).executable } | Where-Object { $_ -match '\\machine-' } | Select-Object -Last 1
    if (-not $built) { 'The test could not be built'; exit 1 }
    Copy-Item $built "$tools\machine-test.exe" -Force
    & "$tools\machine-test.exe" --ignored --nocapture
    exit $LASTEXITCODE
}
finally { Pop-Location }
