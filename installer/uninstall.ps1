<#
.SYNOPSIS
    Uninstalls Canopy Shell and restores the default Windows Explorer shell.
#>
[CmdletBinding()]
param()

$ErrorActionPreference = "Stop"

$InstallDir = Join-Path $env:LOCALAPPDATA "canopy-shell"
$ConfigDir = Join-Path $env:USERPROFILE ".config\canopy-shell"
$StartupShortcut = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\Startup\CanopyShell.lnk"
$WinlogonKey = "HKCU:\Software\Microsoft\Windows NT\CurrentVersion\Winlogon"
$BackupFile = Join-Path $ConfigDir "winlogon_shell_backup.txt"

$running = Get-Process -Name "canopy-shell" -ErrorAction SilentlyContinue
if ($running) {
    Write-Host "Stopping running canopy-shell processes..."
    $running | Stop-Process -Force -ErrorAction SilentlyContinue
    $running | Wait-Process -Timeout 5 -ErrorAction SilentlyContinue
}

$InstalledExe = Join-Path $InstallDir "canopy-shell.exe"
if (Test-Path -Path $InstalledExe -PathType Leaf) {
    $p = Start-Process -FilePath $InstalledExe -ArgumentList "--restore" -PassThru
    if (-not $p.WaitForExit(5000)) { $p.Kill() }
}

if (Test-Path -Path $StartupShortcut -PathType Leaf) {
    Remove-Item -Path $StartupShortcut -Force
    Write-Host "Removed Startup shortcut."
}

if (Test-Path $WinlogonKey) {
    $current = (Get-ItemProperty -Path $WinlogonKey -Name "Shell" -ErrorAction SilentlyContinue).Shell
    if ($current -and $current -like "*canopy-shell.exe*") {
        $rawBackup = if (Test-Path -Path $BackupFile -PathType Leaf) {
            Get-Content -Path $BackupFile -Raw -ErrorAction SilentlyContinue
        } else {
            $null
        }
        $prev = if ($null -ne $rawBackup) { $rawBackup.Trim() } else { "" }

        if (-not [string]::IsNullOrWhiteSpace($prev) -and ($prev -notlike "*canopy-shell.exe*")) {
            Set-ItemProperty -Path $WinlogonKey -Name "Shell" -Value $prev
            Write-Host "Restored previous HKCU Winlogon\Shell: $prev"
        } else {
            Remove-ItemProperty -Path $WinlogonKey -Name "Shell" -ErrorAction SilentlyContinue
            Write-Host "Removed HKCU Winlogon\Shell override (defaults to explorer.exe)."
        }

        if (Test-Path -Path $BackupFile -PathType Leaf) {
            Remove-Item -Path $BackupFile -Force -ErrorAction SilentlyContinue
        }
    }
}

if (Test-Path $InstallDir) {
    Remove-Item -Path $InstallDir -Recurse -Force -ErrorAction SilentlyContinue
    if (-not (Test-Path $InstallDir)) {
        Write-Host "Removed $InstallDir"
    }
}

# Ensure explorer.exe is running if we were in TrueShell mode
if (-not (Get-Process -Name "explorer" -ErrorAction SilentlyContinue)) {
    $ExplorerExe = Join-Path $env:WINDIR "explorer.exe"
    Start-Process $ExplorerExe
    Write-Host "Started $ExplorerExe."
}

Write-Host "Canopy Shell uninstalled. If taskbar/icons are still hidden, sign out and sign back in." -ForegroundColor Green
