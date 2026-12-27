<#
.SYNOPSIS
    Installs Canopy Shell in Hybrid Overlay Mode or True Shell Replacement Mode.
#>
[CmdletBinding()]
param(
    [ValidateSet("Hybrid", "TrueShell", "")]
    [string]$Mode = "",
    [string]$BinaryPath = ""
)

$ErrorActionPreference = "Stop"

$InstallDir = Join-Path $env:LOCALAPPDATA "canopy-shell"
$ConfigDir = Join-Path $env:USERPROFILE ".config\canopy-shell"
$ConfigPath = Join-Path $ConfigDir "config.toml"
$StartupShortcut = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\Startup\CanopyShell.lnk"
$WinlogonKey = "HKCU:\Software\Microsoft\Windows NT\CurrentVersion\Winlogon"
$BackupFile = Join-Path $ConfigDir "winlogon_shell_backup.txt"

if ([string]::IsNullOrWhiteSpace($BinaryPath)) {
    $ScriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
    $Candidates = @(
        (Join-Path $ScriptDir "canopy-shell.exe"),
        (Join-Path $ScriptDir "..\target\release\canopy-shell.exe"),
        (Join-Path $ScriptDir "..\target\x86_64-pc-windows-gnu\release\canopy-shell.exe"),
        (Join-Path $ScriptDir "..\target\x86_64-pc-windows-msvc\release\canopy-shell.exe")
    )
    foreach ($c in $Candidates) {
        if (Test-Path $c) {
            $BinaryPath = (Resolve-Path $c).Path
            break
        }
    }
}

if ([string]::IsNullOrWhiteSpace($BinaryPath) -or -not (Test-Path $BinaryPath)) {
    Write-Error "Could not locate canopy-shell.exe. Build with 'cargo build --release' or pass -BinaryPath."
}

if ([string]::IsNullOrWhiteSpace($Mode)) {
    Write-Host ""
    Write-Host "==========================================" -ForegroundColor Cyan
    Write-Host "          Canopy Shell Installer          " -ForegroundColor Cyan
    Write-Host "==========================================" -ForegroundColor Cyan
    Write-Host ""
    Write-Host "Choose your installation mode:"
    Write-Host "  [1] Hybrid Overlay Mode (Recommended)" -ForegroundColor Green
    Write-Host "      - Keeps explorer.exe running in the background."
    Write-Host "      - Hides the Windows taskbar and desktop icons while running."
    Write-Host "      - Adds a Startup shortcut; press Ctrl+Alt+Shift+R anytime to restore."
    Write-Host ""
    Write-Host "  [2] True Shell Replacement Mode (Advanced)" -ForegroundColor Yellow
    Write-Host "      - Sets HKCU\...\Winlogon\Shell to canopy-shell.exe."
    Write-Host "      - Runs without the Windows desktop shell; Win+E still opens explorer.exe."
    Write-Host "      - Can be reverted anytime using uninstall.ps1."
    Write-Host ""
    $choice = Read-Host "Enter 1 or 2"
    switch ($choice.Trim()) {
        "1" { $Mode = "Hybrid" }
        "2" { $Mode = "TrueShell" }
        default { Write-Error "Invalid selection '$choice'. Aborting." }
    }
}

New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
New-Item -ItemType Directory -Force -Path $ConfigDir | Out-Null

$TargetExe = Join-Path $InstallDir "canopy-shell.exe"
Copy-Item -Path $BinaryPath -Destination $TargetExe -Force
Write-Host "Copied binary to $TargetExe"

$ShellModeToml = if ($Mode -eq "TrueShell") { "TrueShell" } else { "HybridOverlay" }
if (-not (Test-Path $ConfigPath)) {
    $DefaultToml = @"
mode = "$ShellModeToml"
top_panel_height = 32
drawer_width = 340
komorebi_pipe_name = "canopy_komorebi_pipe"
file_manager_cmd = "explorer.exe"

[dock]
auto_hide = false
intellihide = true
height = 52
"@
    Set-Content -Path $ConfigPath -Value $DefaultToml -Encoding UTF8
    Write-Host "Created config at $ConfigPath"
} else {
    $content = Get-Content -Path $ConfigPath -Raw
    if ($content -match '(?m)^mode\s*=') {
        $content = $content -replace '(?m)^mode\s*=.*$', "mode = `"$ShellModeToml`""
    } else {
        $content = "mode = `"$ShellModeToml`"`r`n" + $content
    }
    Set-Content -Path $ConfigPath -Value $content -Encoding UTF8
    Write-Host "Updated mode in $ConfigPath to $ShellModeToml"
}

if ($Mode -eq "Hybrid") {
    if (Test-Path $WinlogonKey) {
        $existingShell = (Get-ItemProperty -Path $WinlogonKey -Name "Shell" -ErrorAction SilentlyContinue).Shell
        if ($existingShell -and $existingShell -like "*canopy-shell.exe*") {
            Remove-ItemProperty -Path $WinlogonKey -Name "Shell" -ErrorAction SilentlyContinue
        }
    }

    $WshShell = New-Object -ComObject WScript.Shell
    $Shortcut = $WshShell.CreateShortcut($StartupShortcut)
    $Shortcut.TargetPath = $TargetExe
    $Shortcut.Arguments = "--mode hybrid"
    $Shortcut.WorkingDirectory = $InstallDir
    $Shortcut.Description = "Canopy Shell (Hybrid Overlay)"
    $Shortcut.Save()
    Write-Host "Created Startup shortcut: $StartupShortcut" -ForegroundColor Green
    Write-Host "Installation complete! Launch '$TargetExe --mode hybrid' or sign out and back in."
} else {
    if (Test-Path $StartupShortcut) {
        Remove-Item -Path $StartupShortcut -Force
    }

    if (-not (Test-Path $WinlogonKey)) {
        New-Item -Path $WinlogonKey -Force | Out-Null
    }
    $prev = (Get-ItemProperty -Path $WinlogonKey -Name "Shell" -ErrorAction SilentlyContinue).Shell
    if ($null -ne $prev -and -not ($prev -like "*canopy-shell.exe*")) {
        Set-Content -Path $BackupFile -Value $prev -Encoding UTF8
    }

    Set-ItemProperty -Path $WinlogonKey -Name "Shell" -Value "`"$TargetExe`" --mode true-shell"
    Write-Host "Configured HKCU Winlogon\Shell -> $TargetExe --mode true-shell" -ForegroundColor Yellow
    Write-Host "Installation complete! Sign out and sign back in to start Canopy Shell."
    Write-Host "To revert to Windows Explorer at any time, run uninstall.ps1."
}
