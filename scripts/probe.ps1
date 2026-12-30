# Builds the libraries that go into watched apps, 64 and 32-bit, and puts them next to the test build.
# -Sample also builds the 32-bit copy of the sample program for the tests.
param([switch]$Sample)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
function Step([scriptblock]$Work) { & $Work; if ($LASTEXITCODE) { Write-Host 'Failed.'; exit 1 } }
$small = 'i686-pc-windows-msvc'
if ((rustup target list --installed) -notcontains $small) { Step { rustup target add $small } }
New-Item -ItemType Directory -Force "$root\target\debug" | Out-Null
Push-Location "$root\probe"
try {
    Step { cargo build --release --quiet --target-dir "$root\target\probe" }
    Step { cargo build --release --quiet --target $small --target-dir "$root\target\probe" }
}
finally { Pop-Location }
Copy-Item "$root\target\probe\release\residue_probe.dll" "$root\target\debug\residue-probe64.dll" -Force
Copy-Item "$root\target\probe\$small\release\residue_probe.dll" "$root\target\debug\residue-probe32.dll" -Force
if ($Sample) {
    Push-Location $root
    try { Step { cargo build -p residue-sample --quiet --target $small } } finally { Pop-Location }
    Copy-Item "$root\target\$small\debug\RSTest_Sample.exe" "$root\target\debug\RSTest_Sample32.exe" -Force
}
