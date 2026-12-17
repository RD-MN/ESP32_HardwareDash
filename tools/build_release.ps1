$ErrorActionPreference = 'Stop'
$RepoRoot = Split-Path -Parent $PSScriptRoot
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"

Write-Host '[1/6] Building Web UI...'
Push-Location (Join-Path $RepoRoot 'web')
npm run typecheck
if ($LASTEXITCODE -ne 0) { Pop-Location; exit $LASTEXITCODE }
npm run build
if ($LASTEXITCODE -ne 0) { Pop-Location; exit $LASTEXITCODE }
Pop-Location

Write-Host '[2/6] Publishing self-contained lhm-bridge (win-x64)...'
$BridgeOut = Join-Path $RepoRoot 'dist\release\lhm-bridge'
if (Test-Path $BridgeOut) { Remove-Item -LiteralPath $BridgeOut -Recurse -Force }
dotnet publish (Join-Path $RepoRoot 'lhm-bridge\LhmBridge.csproj') -c Release -r win-x64 --self-contained true -p:DebugType=none -o $BridgeOut --nologo
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

Write-Host '[3/6] Building Rust host (release + UAC manifest + embedded Web UI)...'
cargo build --release --manifest-path (Join-Path $RepoRoot 'host\Cargo.toml')
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

$RelOut = Join-Path $RepoRoot 'dist\release'
New-Item -ItemType Directory -Force -Path $RelOut | Out-Null
Copy-Item (Join-Path $RepoRoot 'host\target\release\esp32-hwm-host.exe') (Join-Path $RelOut 'esp32-hwm-host.exe') -Force

Write-Host '[4/6] Building ESP32 firmware & staging ESP32_Firmware_v2.zip...'
$PioExe = Join-Path $env:USERPROFILE '.platformio\penv\Scripts\pio.exe'
if (-not (Test-Path $PioExe)) { throw "PlatformIO not found at $PioExe" }
& $PioExe run -d (Join-Path $RepoRoot 'firmware') -e esp32_2432s028r
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

$FwStage = Join-Path $RepoRoot 'dist\firmware_stage'
if (Test-Path $FwStage) { Remove-Item -LiteralPath $FwStage -Recurse -Force }
New-Item -ItemType Directory -Force -Path $FwStage | Out-Null

$PioBuild = Join-Path $RepoRoot 'firmware\.pio\build\esp32_2432s028r'
$BootApp0 = Join-Path $env:USERPROFILE '.platformio\packages\framework-arduinoespressif32\tools\partitions\boot_app0.bin'
Copy-Item (Join-Path $PioBuild 'bootloader.bin') $FwStage -Force
Copy-Item (Join-Path $PioBuild 'partitions.bin') $FwStage -Force
Copy-Item $BootApp0 $FwStage -Force
Copy-Item (Join-Path $PioBuild 'firmware.bin') $FwStage -Force

@"
ESP32-2432S028R Hardware Monitor v2.0.0 Firmware
===============================================
Flash via esptool.py (replace COM9 with your port):

python -m esptool --chip esp32 --port COM9 --baud 921600 --before default_reset --after hard_reset write_flash -z --flash_mode dio --flash_freq 40m --flash_size 4MB ^
  0x1000 bootloader.bin ^
  0x8000 partitions.bin ^
  0xe000 boot_app0.bin ^
  0x10000 firmware.bin
"@ | Set-Content -LiteralPath (Join-Path $FwStage 'FLASH_INSTRUCTIONS.txt') -Encoding ASCII

$FwZip = Join-Path $RepoRoot 'dist\ESP32_Firmware_v2.zip'
if (Test-Path $FwZip) { Remove-Item -LiteralPath $FwZip -Force }
Compress-Archive -Path (Join-Path $FwStage '*') -DestinationPath $FwZip -CompressionLevel Optimal
Remove-Item -LiteralPath $FwStage -Recurse -Force

Write-Host '[5/6] Packaging portable win-x64 zip...'
$PortableZip = Join-Path $RepoRoot 'dist\ESP32_Hardware_Monitor_v2_Portable_win-x64.zip'
if (Test-Path $PortableZip) { Remove-Item -LiteralPath $PortableZip -Force }
Compress-Archive -Path (Join-Path $RelOut '*') -DestinationPath $PortableZip -CompressionLevel Optimal

Write-Host '[6/6] Compiling Inno Setup installer...'
$Iscc = @(
    "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
    "$env:ProgramFiles\Inno Setup 6\ISCC.exe",
    "$env:LocalAppData\Programs\Inno Setup 6\ISCC.exe"
) | Where-Object { Test-Path $_ } | Select-Object -First 1

if (-not $Iscc) {
    throw 'Inno Setup 6 Compiler (ISCC.exe) not found. Install JRSoftware.InnoSetup first.'
}
& $Iscc (Join-Path $RepoRoot 'installer\InstallerScript.iss')
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

Write-Host '=== Release Artifacts Ready ==='
Get-Item (Join-Path $RepoRoot 'dist\installer\ESP32_Hardware_Monitor_v2_Setup.exe'), $PortableZip, $FwZip | Select-Object Name, Length
