# Installs or updates Greg Audio Configurator for the current user and starts it in the tray.
# A running copy is closed first.
#   .\scripts\install.ps1                       uses target\release\GregAudioConfigurator.exe
#   .\scripts\install.ps1 -Source path\to.exe   uses a downloaded exe
param([string]$Source = (Join-Path $PSScriptRoot '..\target\release\GregAudioConfigurator.exe'))
$ErrorActionPreference = 'Stop'

$dest = Join-Path $env:LOCALAPPDATA 'Programs\GregAudioConfigurator'
$exe = Join-Path $dest 'GregAudioConfigurator.exe'

if (-not (Test-Path $Source)) {
    Write-Host "Not found: $Source. Build it first with: cargo build --release"
    return
}
$running = Get-Process GregAudioConfigurator -ErrorAction SilentlyContinue
if ($running) {
    $path = $running[0].Path
    $version = [version](Get-Item $path).VersionInfo.FileVersion
    Write-Host "Closing the running copy ($version)..."
    if ($version -ge [version]'0.1.2') {
        & $path --quit | Out-Null   # piped so PowerShell waits for it
    }
    for ($i = 0; $i -lt 20 -and (Get-Process GregAudioConfigurator -ErrorAction SilentlyContinue); $i++) {
        Start-Sleep -Milliseconds 250
    }
    # Older versions have no --quit; end them directly.
    Get-Process GregAudioConfigurator -ErrorAction SilentlyContinue | Stop-Process -Force
    Start-Sleep -Milliseconds 300
}

New-Item -ItemType Directory -Force $dest | Out-Null
Copy-Item $Source $exe -Force
Start-Process $exe -ArgumentList '--minimized'
Write-Host "Installed to $exe and started in the tray. Checking..."
Start-Sleep -Seconds 8

$proc = Get-Process GregAudioConfigurator -ErrorAction SilentlyContinue
$lnk = Join-Path ([Environment]::GetFolderPath('Programs')) 'Greg Audio Configurator.lnk'
$run = (Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' -ErrorAction SilentlyContinue).GregAudioConfigurator
$pinned = Get-ChildItem 'HKCU:\Control Panel\NotifyIconSettings' -ErrorAction SilentlyContinue |
    Get-ItemProperty | Where-Object { $_.ExecutablePath -like '*GregAudioConfigurator.exe' } | Select-Object -First 1

Write-Host ("Running:          " + [bool]$proc)
Write-Host ("Start menu entry: " + (Test-Path $lnk))
Write-Host ("Starts with Windows: " + ($run -like "*$exe*"))
Write-Host ("Tray icon pinned: " + ($pinned.IsPromoted -eq 1))
