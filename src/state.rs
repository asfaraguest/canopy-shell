use serde::{Deserialize, Serialize};

/// Operating mode of Canopy Shell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ShellMode {
    /// Runs alongside explorer.exe, hiding the Windows taskbar and desktop icons.
    #[default]
    HybridOverlay,
    /// Replaces explorer.exe as the registered Windows shell (Winlogon\Shell).
    TrueShell,
}

/// Integer rectangle in screen coordinates (pixels).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct RectI {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl RectI {
    pub const fn new(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }

    pub const fn width(&self) -> i32 {
        self.right - self.left
    }

    pub const fn height(&self) -> i32 {
        self.bottom - self.top
    }

    pub const fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }

    pub const fn intersects(&self, other: &RectI) -> bool {
        self.left < other.right
            && self.right > other.left
            && self.top < other.bottom
            && self.bottom > other.top
    }
}

/// A pinned application entry on the Canopy bottom dock.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PinnedApp {
    pub name: String,
    pub exec: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub icon_label: String,
}

/// Configuration for the bottom dock.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DockConfig {
    #[serde(default)]
    pub auto_hide: bool,
    #[serde(default = "default_intellihide")]
    pub intellihide: bool,
    #[serde(default = "default_dock_height")]
    pub height: i32,
    #[serde(default = "default_pinned_apps")]
    pub pinned_apps: Vec<PinnedApp>,
}

const fn default_dock_height() -> i32 {
    52
}

const fn default_intellihide() -> bool {
    true
}

fn default_pinned_apps() -> Vec<PinnedApp> {
    DockConfig::default().pinned_apps
}

impl Default for DockConfig {
    fn default() -> Self {
        Self {
            auto_hide: false,
            intellihide: true,
            height: default_dock_height(),
            pinned_apps: vec![
                PinnedApp {
                    name: "Files".to_string(),
                    exec: "explorer.exe".to_string(),
                    args: Vec::new(),
                    icon_label: "FM".to_string(),
                },
                PinnedApp {
                    name: "Terminal".to_string(),
                    exec: "wt.exe".to_string(),
                    args: Vec::new(),
                    icon_label: ">_".to_string(),
                },
                PinnedApp {
                    name: "Browser".to_string(),
                    exec: "msedge.exe".to_string(),
                    args: Vec::new(),
                    icon_label: "WB".to_string(),
                },
                PinnedApp {
                    name: "Settings".to_string(),
                    exec: "ms-settings:".to_string(),
                    args: Vec::new(),
                    icon_label: "ST".to_string(),
                },
            ],
        }
    }
}

/// Persistent shell configuration loaded from TOML.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppConfig {
    #[serde(default)]
    pub mode: ShellMode,
    #[serde(default = "default_top_panel_height")]
    pub top_panel_height: i32,
    #[serde(default = "default_drawer_width")]
    pub drawer_width: i32,
    #[serde(default = "default_komorebi_pipe")]
    pub komorebi_pipe_name: String,
    #[serde(default = "default_file_manager_cmd")]
    pub file_manager_cmd: String,
    #[serde(default)]
    pub dock: DockConfig,
}

const fn default_top_panel_height() -> i32 {
    32
}

const fn default_drawer_width() -> i32 {
    340
}

fn default_komorebi_pipe() -> String {
    "canopy_komorebi_pipe".to_string()
}

fn default_file_manager_cmd() -> String {
    "explorer.exe".to_string()
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            mode: ShellMode::HybridOverlay,
            top_panel_height: default_top_panel_height(),
            drawer_width: default_drawer_width(),
            komorebi_pipe_name: default_komorebi_pipe(),
            file_manager_cmd: default_file_manager_cmd(),
            dock: DockConfig::default(),
        }
    }
}

/// Summary of a managed window from komorebi.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct WindowInfo {
    pub hwnd: isize,
    pub title: String,
    pub exe: String,
    pub rect: Option<RectI>,
}

/// Summary of a komorebi workspace on a monitor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct WorkspaceInfo {
    pub index: usize,
    pub name: String,
    pub layout: String,
    pub focused: bool,
    pub occupied: bool,
    pub window_count: usize,
    pub windows: Vec<WindowInfo>,
}

/// Summary of a monitor tracked by komorebi.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct MonitorInfo {
    pub index: usize,
    pub name: String,
    pub rect: RectI,
    pub focused: bool,
    pub focused_workspace_index: usize,
    pub workspaces: Vec<WorkspaceInfo>,
}

/// Normalized snapshot of komorebi state consumed by the UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct KomorebiSnapshot {
    pub connected: bool,
    pub paused: bool,
    pub focused_monitor_index: usize,
    pub focused_window: Option<WindowInfo>,
    pub monitors: Vec<MonitorInfo>,
}

impl KomorebiSnapshot {
    /// Returns the currently focused monitor, or the first monitor if none is marked focused.
    pub fn active_monitor(&self) -> Option<&MonitorInfo> {
        self.monitors
            .get(self.focused_monitor_index)
            .or_else(|| self.monitors.iter().find(|m| m.focused))
            .or_else(|| self.monitors.first())
    }

    /// Returns the currently focused workspace on the active monitor.
    pub fn active_workspace(&self) -> Option<&WorkspaceInfo> {
        let mon = self.active_monitor()?;
        mon.workspaces
            .get(mon.focused_workspace_index)
            .or_else(|| mon.workspaces.iter().find(|w| w.focused))
            .or_else(|| mon.workspaces.first())
    }
}

/// Notification card shown in the slide-out drawer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotificationItem {
    pub id: u64,
    pub title: String,
    pub body: String,
    pub timestamp: String,
}

/// Windows 11 Quick Settings / Taskbar Quick Panel state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuickSettingsState {
    pub network_connected: bool,
    pub wifi_enabled: bool,
    pub wifi_label: String,
    pub bluetooth_enabled: bool,
    pub airplane_mode: bool,
    pub battery_percent: Option<u8>,
    pub battery_charging: bool,
    pub battery_saver: bool,
    pub night_light: bool,
    pub dnd_enabled: bool,
    /// Display brightness percentage (0..=100).
    pub brightness: u8,
}

impl Default for QuickSettingsState {
    fn default() -> Self {
        Self {
            network_connected: false,
            wifi_enabled: true,
            wifi_label: "Wi-Fi".to_string(),
            bluetooth_enabled: true,
            airplane_mode: false,
            battery_percent: None,
            battery_charging: false,
            battery_saver: false,
            night_light: false,
            dnd_enabled: false,
            brightness: 80,
        }
    }
}

/// Commands dispatched from UI interactions, hotkeys, or IPC.
#[derive(Debug, Clone, PartialEq)]
pub enum ShellCommand {
    FocusWorkspace(usize),
    CycleLayout,
    ToggleFloat,
    Retile,
    TogglePause,
    ToggleDrawer,
    SetDrawerOpen(bool),
    ToggleAppMenu,
    SetAppMenuOpen(bool),
    LaunchApp { exec: String, args: Vec<String> },
    OpenFileManager,
    OpenWindowsSettings,
    SetMasterVolume(f32),
    ToggleMute,
    ToggleWifi,
    ToggleBluetooth,
    ToggleAirplaneMode,
    ToggleBatterySaver,
    ToggleNightLight,
    ToggleDnd,
    SetBrightness(u8),
    OpenQuickSettingsUri(&'static str),
    EmergencyExit,
}

/// Shared runtime state held by the shell loop and rendered by the UI.
#[derive(Debug, Clone)]
pub struct ShellRuntimeState {
    pub config: AppConfig,
    pub komorebi: KomorebiSnapshot,
    pub drawer_open: bool,
    pub app_menu_open: bool,
    pub master_volume: f32,
    pub muted: bool,
    pub quick_settings: QuickSettingsState,
    pub notifications: Vec<NotificationItem>,
}

impl ShellRuntimeState {
    pub fn new(config: AppConfig) -> Self {
        Self {
            config,
            komorebi: KomorebiSnapshot::default(),
            drawer_open: false,
            app_menu_open: false,
            master_volume: 0.75,
            muted: false,
            quick_settings: QuickSettingsState::default(),
            notifications: vec![NotificationItem {
                id: 1,
                title: "Canopy Shell Active".to_string(),
                body: "Press Win+A for Quick Drawer, Win+E for Files, Ctrl+Alt+Shift+R to exit."
                    .to_string(),
                timestamp: "Now".to_string(),
            }],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rect_contains_and_intersects() {
        let a = RectI::new(0, 0, 100, 50);
        let b = RectI::new(50, 25, 150, 75);
        let c = RectI::new(100, 0, 200, 50);
        assert!(a.contains(0, 0));
        assert!(!a.contains(100, 0));
        assert!(a.intersects(&b));
        assert!(!a.intersects(&c));
    }

    #[test]
    fn snapshot_active_accessors() {
        let snap = KomorebiSnapshot {
            connected: true,
            paused: false,
            focused_monitor_index: 0,
            focused_window: None,
            monitors: vec![MonitorInfo {
                index: 0,
                name: "DISPLAY1".to_string(),
                rect: RectI::new(0, 0, 1920, 1080),
                focused: true,
                focused_workspace_index: 1,
                workspaces: vec![
                    WorkspaceInfo {
                        index: 0,
                        name: "1".to_string(),
                        layout: "BSP".to_string(),
                        focused: false,
                        occupied: true,
                        window_count: 1,
                        windows: vec![],
                    },
                    WorkspaceInfo {
                        index: 1,
                        name: "2".to_string(),
                        layout: "Columns".to_string(),
                        focused: true,
                        occupied: true,
                        window_count: 2,
                        windows: vec![],
                    },
                ],
            }],
        };

        assert_eq!(snap.active_monitor().unwrap().name, "DISPLAY1");
        assert_eq!(snap.active_workspace().unwrap().name, "2");
    }
}
