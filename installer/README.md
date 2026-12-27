# Canopy Shell Installer

## Native `.exe` Installer (Recommended)

Build both the shell and the native Windows installer binary:

```powershell
cargo build --release
```

This produces:
- `target\release\canopy-shell.exe`
- `target\release\canopy-shell-installer.exe`

### Interactive Mode

Run `canopy-shell-installer.exe` (with `canopy-shell.exe` in the same folder or in `target\release\`):

```powershell
.\canopy-shell-installer.exe
```

You will be prompted to choose:
1. **Hybrid Overlay Mode** (`--mode hybrid`) — keeps `explorer.exe` running, hides the Windows taskbar and desktop icons while active, and adds a Startup shortcut (`CanopyShell.lnk`). Press `Ctrl+Alt+Shift+R` anytime to restore.
2. **True Shell Replacement Mode** (`--mode trueshell`) — sets `HKCU\Software\Microsoft\Windows NT\CurrentVersion\Winlogon\Shell` to `canopy-shell.exe --mode true-shell` (backing up any existing value). `Win+E` still launches `explorer.exe` as File Manager.
3. **Uninstall** — reverts `Winlogon\Shell`, removes the Startup shortcut, restores desktop icons, and ensures `explorer.exe` is running.

### Non-Interactive CLI Flags

```powershell
.\canopy-shell-installer.exe --install --mode hybrid
.\canopy-shell-installer.exe --install --mode trueshell
.\canopy-shell-installer.exe --uninstall
```

---

## PowerShell Scripts (Alternative)

PowerShell scripts are also provided in this directory:

```powershell
Set-ExecutionPolicy -Scope Process Bypass
.\install.ps1
```

To uninstall and restore Windows Explorer defaults:

```powershell
.\uninstall.ps1
```
