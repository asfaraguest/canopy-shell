<#
.SYNOPSIS
    Uninstalls Canopy Shell and restores the default Windows Explorer shell, taskbar, and desktop icons.
#>
[CmdletBinding()]
param()

$ErrorActionPreference = "Stop"

$InstallDir = Join-Path $env:LOCALAPPDATA "canopy-shell"
$ConfigDir = Join-Path $env:USERPROFILE ".config\canopy-shell"
$StartupShortcut = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\Startup\CanopyShell.lnk"
$WinlogonKey = "HKCU:\Software\Microsoft\Windows NT\CurrentVersion\Winlogon"
$BackupFile = Join-Path $ConfigDir "winlogon_shell_backup.txt"
$ExplorerAdvKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced"

Write-Host "Stopping running canopy-shell processes (if any)..."
Get-Process -Name "canopy-shell" -ErrorAction SilentlyContinue | Stop-Process -Force

if (Test-Path $StartupShortcut) {
    Remove-Item -Path $StartupShortcut -Force
    Write-Host "Removed Startup shortcut."
}

if (Test-Path $WinlogonKey) {
    $current = (Get-ItemProperty -Path $WinlogonKey -Name "Shell" -ErrorAction SilentlyContinue).Shell
    if ($current -and $current -like "*canopy-shell.exe*") {
        if (Test-Path $BackupFile) {
            $prev = (Get-Content -Path $BackupFile -Raw).Trim()
            if (-not [string]::IsNullOrWhiteSpace($prev)) {
                Set-ItemProperty -Path $WinlogonKey -Name "Shell" -Value $prev
                Write-Host "Restored previous HKCU Winlogon\Shell: $prev"
            } else {
                Remove-ItemProperty -Path $WinlogonKey -Name "Shell" -ErrorAction SilentlyContinue
                Write-Host "Removed HKCU Winlogon\Shell override (defaults to explorer.exe)."
            }
        } else {
            Remove-ItemProperty -Path $WinlogonKey -Name "Shell" -ErrorAction SilentlyContinue
            Write-Host "Removed HKCU Winlogon\Shell override (defaults to explorer.exe)."
        }
    }
}

# Ensure desktop icons are visible again
if (Test-Path $ExplorerAdvKey) {
    Set-ItemProperty -Path $ExplorerAdvKey -Name "HideIcons" -Value 0 -Type DWord -ErrorAction SilentlyContinue
}

if (Test-Path $InstallDir) {
    Remove-Item -Path $InstallDir -Recurse -Force -ErrorAction SilentlyContinue
    Write-Host "Removed $InstallDir"
}

# Ensure explorer.exe is running if we were in TrueShell mode
if (-not (Get-Process -Name "explorer" -ErrorAction SilentlyContinue)) {
    Start-Process "explorer.exe"
    Write-Host "Started explorer.exe."
}

Write-Host "Canopy Shell uninstalled. If taskbar/icons are still hidden, sign out and sign back in." -ForegroundColor Green
