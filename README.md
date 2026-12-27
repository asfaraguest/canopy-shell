# Canopy Shell

A lightweight Windows 11 desktop shell replacement written in Rust (Win32 + Direct2D + DirectWrite + DWM Acrylic), integrated with [komorebi](https://github.com/LGUG2Z/komorebi) tiling window management.

## Features

- **Top Panel (32px `SHAppBarMessage` work area)**
  - **Canopy Menu** button with Start Menu `.lnk` shortcut scanner & instant keyboard search.
  - **Komorebi Workspace Pills** (active & occupied indicators, click to focus workspace).
  - **Komorebi Layout Badge** (`BSP`, `Cols`, `Monocle`, `Paused`, click to cycle layout).
  - **Centered Clock & Date** (click to toggle the Quick Drawer).
  - **Active Window Title** & **Windows 11 System Status Cluster** (DND, Wi-Fi/Network, Bluetooth, Volume, Battery %).
- **Bottom Dock (52px)**
  - Pinned applications + running window indicators.
  - **Auto-hide & Intellihide** state machine (reveals on bottom-edge hover, hides when tiled komorebi windows occupy the bottom edge).
- **Slide-out Quick Drawer** (`Win+A`)
  - **Windows 11 Quick Settings Grid**: Wi-Fi, Bluetooth, Airplane Mode, Battery Saver, Night Light, Do Not Disturb, Komorebi Pause/Resume, and Settings.
  - **Brightness & Master Volume Sliders** (`WmiSetBrightness` + `IAudioEndpointVolume`).
  - **Calendar Widget** & **Notification Cards**.
- **Global Hotkeys**
  - `Win+A` — Toggle Quick Drawer
  - `Win+E` — Open File Explorer (`explorer.exe`)
  - `Ctrl+Alt+Shift+R` — Emergency exit & restore Windows taskbar/desktop icons

## Building on Windows 11

```powershell
cargo build --release
```

Produces:
- `target\release\canopy-shell.exe`
- `target\release\canopy-shell-installer.exe`

## Installation (Dual-Mode `.exe` Installer)

Run `canopy-shell-installer.exe` interactively or via CLI flags:

- **Mode 1: Hybrid Overlay Mode** (`--install --mode hybrid`)
  - Keeps `explorer.exe` running, hides the Windows taskbar and desktop icons while Canopy Shell is active, and adds a Startup shortcut (`CanopyShell.lnk`).
- **Mode 2: True Shell Replacement Mode** (`--install --mode trueshell`)
  - Sets `HKCU\Software\Microsoft\Windows NT\CurrentVersion\Winlogon\Shell` to `canopy-shell.exe --mode true-shell` (backing up any existing value). `Win+E` continues to launch `explorer.exe` as File Manager.
- **Uninstall** (`--uninstall`)
  - Safely reverts `Winlogon\Shell`, removes the Startup shortcut, restores desktop icons, and starts `explorer.exe`.

See [installer/README.md](installer/README.md) for full installer details.

## Configuration

Configuration is stored at `%USERPROFILE%\.config\canopy-shell\config.toml`.

## License

MIT — see [LICENSE](LICENSE).
