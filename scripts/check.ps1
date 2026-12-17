# The one command that says whether a change is good: clippy (warnings are errors) and tests of all three Cargo projects.
#   check.ps1              everything
#   check.ps1 -p topbar    only one workspace package
param([Alias('p')][string]$Package)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
# the installer embeds the plugin exes (build.rs), so it cannot compile with an empty payload\
if (-not $Package -and -not (Test-Path "$root\payload\*.exe")) { & "$PSScriptRoot\build-plugins.ps1"; if ($LASTEXITCODE) { exit 1 } }

$runs = if ($Package) { , @($root, @('-p', $Package)) } else {
    @($root, @('--workspace')), @("$root\plugins\rust-search", @()), @("$root\plugins\chrome-rs", @())
}
foreach ($r in $runs) {
    Push-Location $r[0]
    $sel = $r[1]
    cargo clippy @sel --all-targets -- -D warnings; $c = $LASTEXITCODE
    if (-not $c) { cargo test @sel; $c = $LASTEXITCODE }
    Pop-Location
    if ($c) { Write-Host "check: FAILED in $($r[0])" -ForegroundColor Red; exit 1 }
}
Write-Host 'check: OK' -ForegroundColor Green
