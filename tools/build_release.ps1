$ErrorActionPreference = 'Stop'
$RepoRoot = Split-Path -Parent $PSScriptRoot
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"

Write-Host '[1/4] Building Web UI...'
Push-Location (Join-Path $RepoRoot 'web')
npm run typecheck
if ($LASTEXITCODE -ne 0) { Pop-Location; exit $LASTEXITCODE }
npm run build
if ($LASTEXITCODE -ne 0) { Pop-Location; exit $LASTEXITCODE }
Pop-Location

Write-Host '[2/4] Publishing lhm-bridge (.NET 10)...'
$BridgeOut = Join-Path $RepoRoot 'dist\release\lhm-bridge'
dotnet publish (Join-Path $RepoRoot 'lhm-bridge\LhmBridge.csproj') -c Release -o $BridgeOut --nologo
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

Write-Host '[3/4] Building Rust host (release + UAC manifest + embedded Web UI)...'
cargo build --release --manifest-path (Join-Path $RepoRoot 'host\Cargo.toml')
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

Write-Host '[4/4] Staging release bundle...'
$RelOut = Join-Path $RepoRoot 'dist\release'
New-Item -ItemType Directory -Force -Path $RelOut | Out-Null
Copy-Item (Join-Path $RepoRoot 'host\target\release\esp32-hwm-host.exe') (Join-Path $RelOut 'esp32-hwm-host.exe') -Force
Write-Host "Release bundle ready at: $RelOut"
