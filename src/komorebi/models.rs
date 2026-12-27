use serde::{Deserialize, Serialize};

use crate::state::{KomorebiSnapshot, MonitorInfo, RectI, WindowInfo, WorkspaceInfo};

/// Generic ring container used by komorebi for monitors, workspaces, containers, and windows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Ring<T> {
    #[serde(default)]
    pub elements: Vec<T>,
    #[serde(default)]
    pub focused: usize,
}

impl<T> Ring<T> {
    /// Returns a reference to the currently focused element, if in bounds.
    pub fn focused_element(&self) -> Option<&T> {
        self.elements.get(self.focused)
    }
}

/// Screen/work-area rectangle serialized by komorebi.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct KomorebiRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl From<KomorebiRect> for RectI {
    fn from(r: KomorebiRect) -> Self {
        RectI::new(r.left, r.top, r.right, r.bottom)
    }
}

/// Window entry inside a komorebi container or floating list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Window {
    pub hwnd: isize,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub exe: String,
    #[serde(default)]
    pub class: Option<String>,
    #[serde(default)]
    pub rect: Option<KomorebiRect>,
}

impl Window {
    pub fn to_window_info(&self) -> WindowInfo {
        WindowInfo {
            hwnd: self.hwnd,
            title: self.title.clone(),
            exe: self.exe.clone(),
            rect: self.rect.map(RectI::from),
        }
    }
}

/// Container holding one or more stacked/tabbed windows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Container {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub windows: Ring<Window>,
}

/// Komorebi workspace layout representation.
/// Supports both `{"Default": "BSP"}` / `{"Custom": "..."}` and plain `"BSP"` strings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Layout {
    Tagged(TaggedLayout),
    Plain(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TaggedLayout {
    Default(String),
    Custom(String),
}

impl Default for Layout {
    fn default() -> Self {
        Self::Plain("BSP".to_string())
    }
}

impl Layout {
    pub fn display_name(&self) -> &str {
        match self {
            Layout::Tagged(TaggedLayout::Default(name)) => name.as_str(),
            Layout::Tagged(TaggedLayout::Custom(name)) => name.as_str(),
            Layout::Plain(name) => name.as_str(),
        }
    }
}

/// Komorebi workspace on a monitor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Workspace {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub layout: Layout,
    #[serde(default)]
    pub containers: Ring<Container>,
    #[serde(default)]
    pub monocle_container: Option<Container>,
    #[serde(default)]
    pub floating_windows: Vec<Window>,
}

impl Workspace {
    /// Collects all managed windows in this workspace (tiled, monocle, and floating).
    pub fn all_windows(&self) -> Vec<WindowInfo> {
        let mut out = Vec::new();
        for container in &self.containers.elements {
            for win in &container.windows.elements {
                out.push(win.to_window_info());
            }
        }
        if let Some(monocle) = &self.monocle_container {
            for win in &monocle.windows.elements {
                out.push(win.to_window_info());
            }
        }
        for win in &self.floating_windows {
            out.push(win.to_window_info());
        }
        out
    }

    /// Returns the currently focused window in this workspace, if any.
    pub fn focused_window(&self) -> Option<WindowInfo> {
        if let Some(monocle) = &self.monocle_container {
            if let Some(win) = monocle.windows.focused_element() {
                return Some(win.to_window_info());
            }
        }
        if let Some(container) = self.containers.focused_element() {
            if let Some(win) = container.windows.focused_element() {
                return Some(win.to_window_info());
            }
        }
        self.floating_windows.first().map(Window::to_window_info)
    }
}

/// Monitor tracked by komorebi.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Monitor {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub size: Option<KomorebiRect>,
    #[serde(default)]
    pub work_area_size: Option<KomorebiRect>,
    #[serde(default)]
    pub workspaces: Ring<Workspace>,
}

/// Top-level komorebi `State` JSON payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct State {
    #[serde(default)]
    pub monitors: Ring<Monitor>,
    #[serde(default)]
    pub is_paused: bool,
}

impl State {
    /// Converts the raw komorebi `State` into the normalized `KomorebiSnapshot` used by the UI.
    pub fn to_snapshot(&self) -> KomorebiSnapshot {
        let focused_monitor_index = self.monitors.focused;
        let mut monitors = Vec::with_capacity(self.monitors.elements.len());
        let mut focused_window = None;

        for (mon_idx, mon) in self.monitors.elements.iter().enumerate() {
            let mon_focused = mon_idx == focused_monitor_index;
            let focused_ws_idx = mon.workspaces.focused;
            let mut workspaces = Vec::with_capacity(mon.workspaces.elements.len());

            for (ws_idx, ws) in mon.workspaces.elements.iter().enumerate() {
                let ws_focused = ws_idx == focused_ws_idx;
                let windows = ws.all_windows();
                let window_count = windows.len();

                if mon_focused && ws_focused {
                    focused_window = ws.focused_window();
                }

                workspaces.push(WorkspaceInfo {
                    index: ws_idx,
                    name: ws
                        .name
                        .clone()
                        .filter(|n| !n.is_empty())
                        .unwrap_or_else(|| (ws_idx + 1).to_string()),
                    layout: ws.layout.display_name().to_string(),
                    focused: ws_focused,
                    occupied: window_count > 0,
                    window_count,
                    windows,
                });
            }

            let rect = mon
                .size
                .or(mon.work_area_size)
                .map(RectI::from)
                .unwrap_or_default();

            monitors.push(MonitorInfo {
                index: mon_idx,
                name: mon.name.clone(),
                rect,
                focused: mon_focused,
                focused_workspace_index: focused_ws_idx,
                workspaces,
            });
        }

        KomorebiSnapshot {
            connected: true,
            paused: self.is_paused,
            focused_monitor_index,
            focused_window,
            monitors,
        }
    }
}

/// Event metadata inside a komorebi `Notification` message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct NotificationEvent {
    #[serde(rename = "type", default)]
    pub event_type: String,
    #[serde(default)]
    pub content: serde_json::Value,
}

/// Streaming notification emitted by `komorebic subscribe-pipe`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Notification {
    #[serde(default)]
    pub event: NotificationEvent,
    pub state: State,
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_STATE_JSON: &str = r#"{
        "monitors": {
            "elements": [
                {
                    "id": 65537,
                    "name": "DISPLAY1",
                    "device": "\\\\.\\DISPLAY1",
                    "size": { "left": 0, "top": 0, "right": 1920, "bottom": 1080 },
                    "work_area_size": { "left": 0, "top": 32, "right": 1920, "bottom": 1080 },
                    "workspaces": {
                        "elements": [
                            {
                                "name": "I",
                                "layout": { "Default": "BSP" },
                                "containers": {
                                    "elements": [
                                        {
                                            "id": "c1",
                                            "windows": {
                                                "elements": [
                                                    {
                                                        "hwnd": 131072,
                                                        "title": "Windows Terminal",
                                                        "exe": "WindowsTerminal.exe",
                                                        "class": "CASCADIA_HOSTING_WINDOW_CLASS",
                                                        "rect": { "left": 0, "top": 32, "right": 960, "bottom": 1080 }
                                                    }
                                                ],
                                                "focused": 0
                                            }
                                        },
                                        {
                                            "id": "c2",
                                            "windows": {
                                                "elements": [
                                                    {
                                                        "hwnd": 262144,
                                                        "title": "Mozilla Firefox",
                                                        "exe": "firefox.exe",
                                                        "rect": { "left": 960, "top": 32, "right": 1920, "bottom": 1080 }
                                                    }
                                                ],
                                                "focused": 0
                                            }
                                        }
                                    ],
                                    "focused": 1
                                },
                                "monocle_container": null,
                                "floating_windows": []
                            },
                            {
                                "name": "II",
                                "layout": { "Default": "Columns" },
                                "containers": {
                                    "elements": [],
                                    "focused": 0
                                },
                                "monocle_container": null,
                                "floating_windows": []
                            }
                        ],
                        "focused": 0
                    }
                }
            ],
            "focused": 0
        },
        "is_paused": false
    }"#;

    const SAMPLE_NOTIFICATION_JSON: &str = r#"{
        "event": {
            "type": "FocusWorkspaceNumber",
            "content": 1
        },
        "state": {
            "monitors": {
                "elements": [
                    {
                        "name": "DISPLAY1",
                        "size": { "left": 0, "top": 0, "right": 2560, "bottom": 1440 },
                        "workspaces": {
                            "elements": [
                                {
                                    "name": null,
                                    "layout": "BSP",
                                    "containers": { "elements": [], "focused": 0 },
                                    "floating_windows": []
                                },
                                {
                                    "name": "Code",
                                    "layout": { "Custom": "UltrawideVerticalStack" },
                                    "containers": { "elements": [], "focused": 0 },
                                    "monocle_container": {
                                        "id": "mono1",
                                        "windows": {
                                            "elements": [
                                                {
                                                    "hwnd": 999001,
                                                    "title": "Visual Studio Code",
                                                    "exe": "Code.exe"
                                                }
                                            ],
                                            "focused": 0
                                        }
                                    },
                                    "floating_windows": [
                                        {
                                            "hwnd": 999002,
                                            "title": "Calculator",
                                            "exe": "CalculatorApp.exe"
                                        }
                                    ]
                                }
                            ],
                            "focused": 1
                        }
                    }
                ],
                "focused": 0
            },
            "is_paused": true
        }
    }"#;

    #[test]
    fn parse_komorebi_state_and_convert_to_snapshot() {
        let state: State = serde_json::from_str(SAMPLE_STATE_JSON).expect("valid komorebi State");
        let snap = state.to_snapshot();

        assert!(snap.connected);
        assert!(!snap.paused);
        assert_eq!(snap.focused_monitor_index, 0);
        assert_eq!(snap.monitors.len(), 1);

        let mon = snap.active_monitor().unwrap();
        assert_eq!(mon.name, "DISPLAY1");
        assert_eq!(mon.rect, RectI::new(0, 0, 1920, 1080));
        assert_eq!(mon.workspaces.len(), 2);

        let ws0 = &mon.workspaces[0];
        assert_eq!(ws0.name, "I");
        assert_eq!(ws0.layout, "BSP");
        assert!(ws0.focused);
        assert!(ws0.occupied);
        assert_eq!(ws0.window_count, 2);

        let ws1 = &mon.workspaces[1];
        assert_eq!(ws1.name, "II");
        assert_eq!(ws1.layout, "Columns");
        assert!(!ws1.focused);
        assert!(!ws1.occupied);
        assert_eq!(ws1.window_count, 0);

        let focused = snap.focused_window.as_ref().unwrap();
        assert_eq!(focused.hwnd, 262144);
        assert_eq!(focused.title, "Mozilla Firefox");
        assert_eq!(focused.exe, "firefox.exe");
    }

    #[test]
    fn parse_komorebi_notification_with_monocle_and_floating() {
        let notif: Notification =
            serde_json::from_str(SAMPLE_NOTIFICATION_JSON).expect("valid komorebi Notification");
        assert_eq!(notif.event.event_type, "FocusWorkspaceNumber");
        assert_eq!(notif.event.content, serde_json::json!(1));

        let snap = notif.state.to_snapshot();
        assert!(snap.paused);
        let ws0 = &snap.monitors[0].workspaces[0];
        assert_eq!(ws0.name, "1");
        assert_eq!(ws0.layout, "BSP");

        let ws1 = snap.active_workspace().unwrap();
        assert_eq!(ws1.name, "Code");
        assert_eq!(ws1.layout, "UltrawideVerticalStack");
        assert_eq!(ws1.window_count, 2);
        assert!(ws1.occupied);

        let focused = snap.focused_window.as_ref().unwrap();
        assert_eq!(focused.hwnd, 999001);
        assert_eq!(focused.title, "Visual Studio Code");
    }
}
