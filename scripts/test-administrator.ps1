# Run this from PowerShell as administrator. It watches only the sample program of this project.
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
if (-not ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) { 'Start PowerShell as administrator first.'; exit 1 }
Push-Location $root
try {
    cargo build -p residue-sample --quiet
    if ($LASTEXITCODE) { exit 1 }
    & "$PSScriptRoot\probe.ps1" -Sample
    cargo test -p residue-engine --test administrator -- --ignored --nocapture
    if ($LASTEXITCODE) { exit 1 }
    cargo test -p residue-engine --test watching nothing_goes_in_when_it_is_watched_from_outside
    exit $LASTEXITCODE
}
finally { Pop-Location }
