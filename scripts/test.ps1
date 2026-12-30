# Runs every test that needs no administrator rights. The builds made here remove nothing but items named RSTest_.
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
function Step([scriptblock]$Work) { & $Work; if ($LASTEXITCODE) { Write-Host 'Failed.'; exit 1 } }
Push-Location "$root\app"
try {
    if (-not (Test-Path node_modules)) { Step { npm ci --no-fund --no-audit } }
    # Tests start the sample program and use the probe, so they come first.
    Step { cargo build -p residue-sample --quiet }
    & "$PSScriptRoot\probe.ps1" -Sample
    Step { cargo test --workspace --quiet }
    Step { npm run build }
    Step { npm test }
    Step { cargo build -p residue-app --features tauri/custom-protocol --quiet }
    Step { node e2e/run.mjs "$root\target\debug\residue-app.exe" }
}
finally { Pop-Location }
'All passed.'
