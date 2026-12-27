<#
.SYNOPSIS
    Installs Canopy Shell in Hybrid Overlay Mode or True Shell Replacement Mode.
#>
[CmdletBinding(SupportsShouldProcess = $true)]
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
$Utf8NoBom = [System.Text.UTF8Encoding]::new($false)

if ([string]::IsNullOrWhiteSpace($BinaryPath)) {
    $ScriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
    $Candidates = @(
        (Join-Path $ScriptDir "canopy-shell.exe"),
        (Join-Path $ScriptDir "..\target\release\canopy-shell.exe"),
        (Join-Path $ScriptDir "..\target\x86_64-pc-windows-gnu\release\canopy-shell.exe"),
        (Join-Path $ScriptDir "..\target\x86_64-pc-windows-msvc\release\canopy-shell.exe")
    )
    foreach ($c in $Candidates) {
        if (Test-Path -Path $c -PathType Leaf) {
            $BinaryPath = (Resolve-Path $c).Path
            break
        }
    }
}

if ([string]::IsNullOrWhiteSpace($BinaryPath) -or -not (Test-Path -Path $BinaryPath -PathType Leaf)) {
    Write-Error "Could not locate canopy-shell.exe. Build with 'cargo build --release' or pass -BinaryPath."
    exit 1
}

if ([System.IO.Path]::GetExtension($BinaryPath).ToLowerInvariant() -ne ".exe") {
    Write-Error "BinaryPath must point to a .exe file: $BinaryPath"
    exit 1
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
        default {
            Write-Error "Invalid selection '$choice'. Aborting."
            exit 1
        }
    }
}

if ($PSCmdlet.ShouldProcess($InstallDir, "Install Canopy Shell ($Mode)")) {
    New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
    New-Item -ItemType Directory -Force -Path $ConfigDir | Out-Null

    $running = Get-Process -Name "canopy-shell" -ErrorAction SilentlyContinue
    if ($running) {
        Write-Host "Stopping running canopy-shell process..."
        $running | Stop-Process -Force -ErrorAction SilentlyContinue
        $running | Wait-Process -Timeout 5 -ErrorAction SilentlyContinue
    }

    $TargetExe = Join-Path $InstallDir "canopy-shell.exe"
    Copy-Item -Path $BinaryPath -Destination $TargetExe -Force
    Write-Host "Copied binary to $TargetExe"

    $ShellModeToml = if ($Mode -eq "TrueShell") { "TrueShell" } else { "HybridOverlay" }
    if (-not (Test-Path -Path $ConfigPath -PathType Leaf)) {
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
        [System.IO.File]::WriteAllText($ConfigPath, $DefaultToml, $Utf8NoBom)
        Write-Host "Created config at $ConfigPath"
    } else {
        $lines = [System.IO.File]::ReadAllLines($ConfigPath)
        $updated = $false
        $inRoot = $true
        $outLines = New-Object System.Collections.Generic.List[string]
        foreach ($line in $lines) {
            $trimmed = $line.Trim()
            if ($inRoot -and $trimmed.StartsWith("[")) {
                if (-not $updated) {
                    $outLines.Add("mode = `"$ShellModeToml`"")
                    $updated = $true
                }
                $inRoot = $false
            }
            if ($inRoot -and ($line -match '^\s*mode\s*=')) {
                if (-not $updated) {
                    $outLines.Add("mode = `"$ShellModeToml`"")
                    $updated = $true
                }
                continue
            }
            $outLines.Add($line)
        }
        if (-not $updated) {
            $outLines.Insert(0, "mode = `"$ShellModeToml`"")
        }
        [System.IO.File]::WriteAllText($ConfigPath, ($outLines -join "`r`n") + "`r`n", $Utf8NoBom)
        Write-Host "Updated top-level mode in $ConfigPath to $ShellModeToml"
    }

    if ($Mode -eq "Hybrid") {
        if (Test-Path $WinlogonKey) {
            $existingShell = (Get-ItemProperty -Path $WinlogonKey -Name "Shell" -ErrorAction SilentlyContinue).Shell
            if ($existingShell -and $existingShell -like "*canopy-shell.exe*") {
                $rawBackup = Get-Content -Path $BackupFile -Raw -ErrorAction SilentlyContinue
                $prev = if ($null -ne $rawBackup) { $rawBackup.Trim() } else { "" }
                if (-not [string]::IsNullOrWhiteSpace($prev) -and ($prev -notlike "*canopy-shell.exe*")) {
                    Set-ItemProperty -Path $WinlogonKey -Name "Shell" -Value $prev
                    Write-Host "Restored previous HKCU Winlogon\Shell: $prev"
                } else {
                    Remove-ItemProperty -Path $WinlogonKey -Name "Shell" -ErrorAction SilentlyContinue
                }
                if (Test-Path $BackupFile) { Remove-Item -Path $BackupFile -Force -ErrorAction SilentlyContinue }
            }
        }

        $WshShell = $null
        $Shortcut = $null
        try {
            $WshShell = New-Object -ComObject WScript.Shell
            $Shortcut = $WshShell.CreateShortcut($StartupShortcut)
            $Shortcut.TargetPath = $TargetExe
            $Shortcut.Arguments = "--mode hybrid"
            $Shortcut.WorkingDirectory = $InstallDir
            $Shortcut.Description = "Canopy Shell (Hybrid Overlay)"
            $Shortcut.Save()
        } finally {
            if ($null -ne $Shortcut) { [void][System.Runtime.InteropServices.Marshal]::ReleaseComObject($Shortcut) }
            if ($null -ne $WshShell) { [void][System.Runtime.InteropServices.Marshal]::ReleaseComObject($WshShell) }
        }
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
            [System.IO.File]::WriteAllText($BackupFile, $prev, $Utf8NoBom)
        }

        Set-ItemProperty -Path $WinlogonKey -Name "Shell" -Value "`"$TargetExe`" --mode true-shell"
        Write-Host "Configured HKCU Winlogon\Shell -> $TargetExe --mode true-shell" -ForegroundColor Yellow
        Write-Host "Installation complete! Sign out and sign back in to start Canopy Shell."
        Write-Host "To revert to Windows Explorer at any time, run uninstall.ps1."
    }
}
