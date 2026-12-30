# Builds the installer. This is the only build that can remove real leftovers. It only builds and never installs anything.
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$cargo = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE '.cargo' }
# Messages in the program name source files. Leave out where they were built.
$env:CARGO_ENCODED_RUSTFLAGS = @("--remap-path-prefix=$env:USERPROFILE=~", "--remap-path-prefix=$cargo=cargo", "--remap-path-prefix=$root=residue", '-Ctarget-feature=+crt-static') -join [char]0x1f
Push-Location "$root\app"
try {
    if (-not (Test-Path node_modules)) { npm ci --no-fund --no-audit; if ($LASTEXITCODE) { exit 1 } }
    & "$PSScriptRoot\probe.ps1"
    # Reads hostile files on its own, so it is a program of its own. The other one goes into the sandbox.
    cargo build --release --quiet -p residue-worker -p residue-sandbox
    if ($LASTEXITCODE) { exit 1 }
    # Only here: in test builds these would land on top of their own ones.
    npx tauri build --features real --config src-tauri\installer.json
    if ($LASTEXITCODE) { exit 1 }
    New-Item -ItemType Directory -Force "$root\dist" | Out-Null
    $version = (Get-Content src-tauri\tauri.conf.json -Raw | ConvertFrom-Json).version
    Copy-Item "$root\target\release\bundle\nsis\Residue_${version}_x64-setup.exe" "$root\dist" -Force
    Get-ChildItem "$root\dist" | Select-Object Name, Length
}
finally { Pop-Location }
