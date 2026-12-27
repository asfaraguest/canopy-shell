use crate::state::{RectI, ShellCommand, ShellRuntimeState, WorkspaceInfo};
use crate::ui::renderer::{hit_test, HitRegion, RectF};
#[cfg(windows)]
use crate::ui::renderer::{TextAlign, TextStyle};
#[cfg(windows)]
use crate::ui::theme::CanopyTheme;

/// System indicator snapshot rendered on the right side and center of the top panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemStatus {
    pub time_text: String,
    pub date_text: String,
    pub battery_percent: Option<u8>,
    pub on_ac_power: bool,
    pub network_connected: bool,
}

impl Default for SystemStatus {
    fn default() -> Self {
        Self {
            time_text: "12:00".to_string(),
            date_text: "Mon Jan 01".to_string(),
            battery_percent: None,
            on_ac_power: false,
            network_connected: false,
        }
    }
}

/// Formats komorebi layout names into compact panel badges.
pub fn format_layout_badge(layout: &str) -> &'static str {
    match layout.to_ascii_lowercase().as_str() {
        "bsp" => "BSP",
        "columns" | "cols" => "Cols",
        "rows" => "Rows",
        "monocle" => "Monocle",
        "verticalstack" | "vertical_stack" => "VStack",
        "horizontalstack" | "horizontal_stack" => "HStack",
        "ultrawideverticalstack" | "ultrawide_vertical_stack" => "UWStack",
        "grid" => "Grid",
        "rightmainverticalstack" => "RMStack",
        _ => "Tile",
    }
}

/// Truncates a window title to `max_chars` with an ellipsis if needed.
pub fn truncate_title(title: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let count = title.chars().count();
    if count <= max_chars {
        return title.to_string();
    }
    if max_chars <= 3 {
        return title.chars().take(max_chars).collect();
    }
    let mut out: String = title.chars().take(max_chars - 3).collect();
    out.push_str("...");
    out
}

/// Computed layout for a workspace pill in the top panel.
#[derive(Debug, Clone, PartialEq)]
pub struct WorkspacePillLayout {
    pub index: usize,
    pub label: String,
    pub rect: RectF,
    pub focused: bool,
    pub occupied: bool,
}

/// Complete computed layout & hit regions for the Canopy Top Panel.
#[derive(Debug, Clone)]
pub struct TopPanelLayout {
    pub bounds: RectF,
    pub menu_button: RectF,
    pub menu_active: bool,
    pub workspace_pills: Vec<WorkspacePillLayout>,
    pub layout_badge: RectF,
    pub layout_text: String,
    pub paused_badge: Option<RectF>,
    pub clock_rect: RectF,
    pub clock_label: String,
    pub title_rect: RectF,
    pub active_title: String,
    pub status_cluster_rect: RectF,
    pub dnd_rect: Option<RectF>,
    pub volume_rect: RectF,
    pub volume_label: String,
    pub network_rect: RectF,
    pub network_label: String,
    pub network_active: bool,
    pub bluetooth_rect: RectF,
    pub bluetooth_active: bool,
    pub battery_rect: Option<RectF>,
    pub battery_label: String,
    pub drawer_button: RectF,
    pub drawer_active: bool,
    pub hit_regions: Vec<HitRegion<ShellCommand>>,
}

/// Canopy Top Panel state and interaction handler.
#[derive(Debug, Default)]
pub struct TopPanel {
    pub hovered_point: Option<(f32, f32)>,
}

impl TopPanel {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn on_mouse_move(&mut self, x: f32, y: f32) {
        self.hovered_point = Some((x, y));
    }

    pub fn on_mouse_leave(&mut self) {
        self.hovered_point = None;
    }

    pub fn on_click(&self, layout: &TopPanelLayout, x: f32, y: f32) -> Option<ShellCommand> {
        hit_test(&layout.hit_regions, x, y)
    }

    /// Computes all widget rectangles and hit regions in local panel coordinates `(0..width, 0..height)`.
    pub fn compute_layout(
        &self,
        panel_rect: RectI,
        state: &ShellRuntimeState,
        status: &SystemStatus,
    ) -> TopPanelLayout {
        let w = panel_rect.width().max(320) as f32;
        let h = panel_rect.height().max(24) as f32;
        let bounds = RectF::new(0.0, 0.0, w, h);
        let pad_y = 4.0;
        let pill_h = (h - pad_y * 2.0).max(18.0);
        let mut hit_regions = Vec::new();

        // --- Left section: Canopy Menu + Workspace Pills + Layout Badge ---
        let mut x = 8.0;
        let menu_w = 78.0;
        let menu_button = RectF::new(x, pad_y, x + menu_w, pad_y + pill_h);
        hit_regions.push(HitRegion::new(menu_button, ShellCommand::ToggleAppMenu));
        x += menu_w + 8.0;

        let default_ws;
        let workspaces: &[WorkspaceInfo] = match state.komorebi.active_monitor() {
            Some(mon) if !mon.workspaces.is_empty() => &mon.workspaces,
            _ => {
                default_ws = [WorkspaceInfo {
                    index: 0,
                    name: "1".to_string(),
                    layout: "BSP".to_string(),
                    focused: true,
                    occupied: false,
                    window_count: 0,
                    windows: Vec::new(),
                }];
                &default_ws
            }
        };

        let mut workspace_pills = Vec::with_capacity(workspaces.len());
        for ws in workspaces {
            let label = if ws.name.trim().is_empty() {
                (ws.index + 1).to_string()
            } else {
                ws.name.clone()
            };
            let pill_w = (24.0 + label.chars().count() as f32 * 6.5).max(28.0);
            let rect = RectF::new(x, pad_y, x + pill_w, pad_y + pill_h);
            hit_regions.push(HitRegion::new(rect, ShellCommand::FocusWorkspace(ws.index)));
            workspace_pills.push(WorkspacePillLayout {
                index: ws.index,
                label,
                rect,
                focused: ws.focused,
                occupied: ws.occupied || ws.window_count > 0,
            });
            x += pill_w + 4.0;
        }

        x += 4.0;
        let active_layout_str = state
            .komorebi
            .active_workspace()
            .map(|ws| ws.layout.as_str())
            .unwrap_or("BSP");
        let layout_text = format_layout_badge(active_layout_str).to_string();
        let layout_w = (layout_text.chars().count() as f32 * 7.5 + 18.0).max(48.0);
        let layout_badge = RectF::new(x, pad_y, x + layout_w, pad_y + pill_h);
        hit_regions.push(HitRegion::new(layout_badge, ShellCommand::CycleLayout));
        x += layout_w + 6.0;

        let paused_badge = if state.komorebi.paused {
            let pw = 56.0;
            let pr = RectF::new(x, pad_y, x + pw, pad_y + pill_h);
            hit_regions.push(HitRegion::new(pr, ShellCommand::TogglePause));
            x += pw + 6.0;
            Some(pr)
        } else {
            None
        };

        // --- Right section: Drawer trigger + Win11 System Status Cluster ---
        let mut rx = w - 8.0;

        let drawer_w = 34.0;
        let drawer_button = RectF::new(rx - drawer_w, pad_y, rx, pad_y + pill_h);
        hit_regions.push(HitRegion::new(drawer_button, ShellCommand::ToggleDrawer));
        rx -= drawer_w + 6.0;

        let cluster_right = rx;
        let qs = &state.quick_settings;

        // Battery (prefer QuickSettingsState, fallback to SystemStatus)
        let bat_pct = qs.battery_percent.or(status.battery_percent);
        let on_ac = qs.battery_charging || status.on_ac_power;
        let (battery_rect, battery_label) = match bat_pct {
            Some(pct) => {
                let lbl = if qs.battery_saver {
                    format!("SAV {}%", pct)
                } else if on_ac {
                    format!("AC {}%", pct)
                } else {
                    format!("BAT {}%", pct)
                };
                let bw = (lbl.chars().count() as f32 * 6.8 + 12.0).max(56.0);
                let br = RectF::new(rx - bw, pad_y, rx, pad_y + pill_h);
                rx -= bw + 4.0;
                (Some(br), lbl)
            }
            None => (None, String::new()),
        };

        // Volume
        let volume_label = if state.muted {
            "MUTE".to_string()
        } else {
            let pct = (state.master_volume.clamp(0.0, 1.0) * 100.0).round() as u32;
            format!("VOL {}%", pct)
        };
        let vol_w = (volume_label.chars().count() as f32 * 6.8 + 12.0).max(58.0);
        let volume_rect = RectF::new(rx - vol_w, pad_y, rx, pad_y + pill_h);
        rx -= vol_w + 4.0;

        // Bluetooth
        let bt_w = 32.0;
        let bluetooth_rect = RectF::new(rx - bt_w, pad_y, rx, pad_y + pill_h);
        let bluetooth_active = qs.bluetooth_enabled && !qs.airplane_mode;
        rx -= bt_w + 4.0;

        // Wi-Fi / Airplane / Network
        let network_online = qs.network_connected || status.network_connected;
        let (network_label, network_active) = if qs.airplane_mode {
            ("AIR".to_string(), false)
        } else if network_online {
            let lbl = if qs.wifi_label.is_empty() {
                "Wi-Fi".to_string()
            } else {
                truncate_title(&qs.wifi_label, 10)
            };
            (lbl, true)
        } else {
            ("OFF".to_string(), false)
        };
        let net_w = (network_label.chars().count() as f32 * 6.8 + 14.0).max(46.0);
        let network_rect = RectF::new(rx - net_w, pad_y, rx, pad_y + pill_h);
        rx -= net_w + 4.0;

        // Do Not Disturb badge
        let dnd_rect = if qs.dnd_enabled {
            let dw = 38.0;
            let dr = RectF::new(rx - dw, pad_y, rx, pad_y + pill_h);
            rx -= dw + 4.0;
            Some(dr)
        } else {
            None
        };

        let cluster_left = rx + 4.0;
        let status_cluster_rect = RectF::new(cluster_left, pad_y, cluster_right, pad_y + pill_h);
        hit_regions.push(HitRegion::new(
            status_cluster_rect,
            ShellCommand::ToggleDrawer,
        ));

        // --- Center section: Clock & Date (clamped between left pills and right cluster) ---
        let clock_label = format!("{}  {}", status.time_text, status.date_text);
        let min_clock_left = x + 8.0;
        let max_clock_right = (cluster_left - 8.0).max(min_clock_left);
        let available_center_w = (max_clock_right - min_clock_left).max(0.0);
        let ideal_clock_w = (clock_label.chars().count() as f32 * 7.2 + 20.0).max(140.0);
        let clock_w = ideal_clock_w.min(available_center_w);
        let max_clock_left = (max_clock_right - clock_w).max(min_clock_left);
        let clock_left = ((w - clock_w) * 0.5).clamp(min_clock_left, max_clock_left);
        let clock_rect = RectF::new(clock_left, pad_y, clock_left + clock_w, pad_y + pill_h);
        if clock_w > 12.0 {
            hit_regions.push(HitRegion::new(clock_rect, ShellCommand::ToggleDrawer));
        }

        // --- Active Window Title (placed between clock and status cluster if space permits) ---
        let title_left = clock_rect.right + 10.0;
        let title_right = (cluster_left - 10.0).max(title_left);
        let title_rect = RectF::new(title_left, pad_y, title_right, pad_y + pill_h);
        let raw_title = state
            .komorebi
            .focused_window
            .as_ref()
            .map(|win| win.title.as_str())
            .unwrap_or("Desktop");
        let max_title_chars = ((title_rect.width() / 7.2).floor() as usize).clamp(0, 42);
        let active_title = truncate_title(raw_title, max_title_chars);

        TopPanelLayout {
            bounds,
            menu_button,
            menu_active: state.app_menu_open,
            workspace_pills,
            layout_badge,
            layout_text,
            paused_badge,
            clock_rect,
            clock_label,
            title_rect,
            active_title,
            status_cluster_rect,
            dnd_rect,
            volume_rect,
            volume_label,
            network_rect,
            network_label,
            network_active,
            bluetooth_rect,
            bluetooth_active,
            battery_rect,
            battery_label,
            drawer_button,
            drawer_active: state.drawer_open,
            hit_regions,
        }
    }

    #[cfg(windows)]
    pub fn render(
        &self,
        renderer: &crate::ui::renderer::D2DRenderer,
        layout: &TopPanelLayout,
        theme: &CanopyTheme,
    ) {
        let p = &theme.palette;
        let is_hovered = |r: RectF| -> bool {
            self.hovered_point
                .map(|(hx, hy)| r.contains(hx, hy))
                .unwrap_or(false)
        };

        renderer.fill_rect(layout.bounds, p.panel_bg);
        // Subtle 1px bottom border
        renderer.fill_rect(
            RectF::new(
                layout.bounds.left,
                layout.bounds.bottom - 1.0,
                layout.bounds.right,
                layout.bounds.bottom,
            ),
            p.border,
        );

        // Canopy Menu button
        let menu_bg = if layout.menu_active {
            p.accent
        } else if is_hovered(layout.menu_button) {
            p.pill_hover
        } else {
            p.pill_bg
        };
        renderer.draw_badge(
            layout.menu_button,
            theme.metrics.pill_radius,
            menu_bg,
            Some(p.border),
            "Canopy",
            p.text_primary,
            TextStyle::BodyBold,
        );

        // Workspace pills
        for pill in &layout.workspace_pills {
            let bg = if pill.focused {
                p.accent
            } else if is_hovered(pill.rect) {
                p.pill_hover
            } else {
                p.pill_bg
            };
            let text_col = if pill.focused {
                p.text_primary
            } else if pill.occupied {
                p.text_secondary
            } else {
                p.text_muted
            };
            renderer.draw_badge(
                pill.rect,
                theme.metrics.pill_radius,
                bg,
                None,
                &pill.label,
                text_col,
                TextStyle::BodyBold,
            );
            if pill.occupied && !pill.focused {
                renderer.fill_circle(pill.rect.center_x(), pill.rect.bottom - 2.5, 2.0, p.accent);
            }
        }

        // Komorebi layout badge
        let layout_bg = if is_hovered(layout.layout_badge) {
            p.pill_hover
        } else {
            p.pill_bg
        };
        renderer.draw_badge(
            layout.layout_badge,
            theme.metrics.pill_radius,
            layout_bg,
            Some(p.border),
            &layout.layout_text,
            p.accent,
            TextStyle::Small,
        );

        if let Some(pr) = layout.paused_badge {
            renderer.draw_badge(
                pr,
                theme.metrics.pill_radius,
                p.warning.with_alpha(0.25),
                Some(p.warning),
                "Paused",
                p.warning,
                TextStyle::Small,
            );
        }

        // Center Clock
        let clock_bg = if is_hovered(layout.clock_rect) {
            p.pill_hover
        } else {
            p.panel_bg.with_alpha(0.0)
        };
        renderer.draw_badge(
            layout.clock_rect,
            theme.metrics.pill_radius,
            clock_bg,
            None,
            &layout.clock_label,
            p.text_primary,
            TextStyle::BodyBold,
        );

        // Active window title
        if layout.title_rect.width() > 24.0 && !layout.active_title.is_empty() {
            renderer.draw_text(
                &layout.active_title,
                layout.title_rect,
                p.text_secondary,
                TextStyle::Small,
                TextAlign::Right,
            );
        }

        // Windows 11 System Status Cluster (clicking opens Drawer)
        let cluster_bg = if is_hovered(layout.status_cluster_rect) {
            p.pill_hover
        } else {
            p.pill_bg
        };
        renderer.fill_rounded_rect(
            layout.status_cluster_rect,
            theme.metrics.pill_radius,
            cluster_bg,
        );

        if let Some(dr) = layout.dnd_rect {
            renderer.draw_badge(
                dr,
                theme.metrics.pill_radius,
                p.accent.with_alpha(0.30),
                Some(p.accent),
                "DND",
                p.text_primary,
                TextStyle::Small,
            );
        }

        renderer.draw_text(
            &layout.network_label,
            layout.network_rect,
            if layout.network_active {
                p.success
            } else {
                p.text_muted
            },
            TextStyle::Small,
            TextAlign::Center,
        );

        renderer.draw_text(
            "BT",
            layout.bluetooth_rect,
            if layout.bluetooth_active {
                p.accent
            } else {
                p.text_muted
            },
            TextStyle::Small,
            TextAlign::Center,
        );

        renderer.draw_text(
            &layout.volume_label,
            layout.volume_rect,
            p.text_secondary,
            TextStyle::Small,
            TextAlign::Center,
        );

        if let Some(br) = layout.battery_rect {
            renderer.draw_text(
                &layout.battery_label,
                br,
                p.text_secondary,
                TextStyle::Small,
                TextAlign::Center,
            );
        }

        // Drawer trigger button
        let drawer_bg = if layout.drawer_active {
            p.accent
        } else if is_hovered(layout.drawer_button) {
            p.pill_hover
        } else {
            p.pill_bg
        };
        renderer.draw_badge(
            layout.drawer_button,
            theme.metrics.pill_radius,
            drawer_bg,
            Some(p.border),
            "=",
            p.text_primary,
            TextStyle::Icon,
        );
    }
}

/// Polls local time and battery status on Windows.
#[cfg(windows)]
pub fn poll_system_status() -> SystemStatus {
    use windows::Win32::Foundation::SYSTEMTIME;
    use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};

    #[link(name = "kernel32")]
    extern "system" {
        fn GetLocalTime(lp_system_time: *mut SYSTEMTIME);
    }

    let mut st = SYSTEMTIME::default();
    unsafe { GetLocalTime(&mut st) };
    let weekday = match st.wDayOfWeek {
        0 => "Sun",
        1 => "Mon",
        2 => "Tue",
        3 => "Wed",
        4 => "Thu",
        5 => "Fri",
        _ => "Sat",
    };
    let month = match st.wMonth {
        1 => "Jan",
        2 => "Feb",
        3 => "Mar",
        4 => "Apr",
        5 => "May",
        6 => "Jun",
        7 => "Jul",
        8 => "Aug",
        9 => "Sep",
        10 => "Oct",
        11 => "Nov",
        _ => "Dec",
    };

    let mut power = SYSTEM_POWER_STATUS::default();
    let (battery_percent, on_ac_power) = if unsafe { GetSystemPowerStatus(&mut power) }.is_ok() {
        let pct = if power.BatteryLifePercent <= 100 {
            Some(power.BatteryLifePercent)
        } else {
            None
        };
        (pct, power.ACLineStatus == 1)
    } else {
        (None, false)
    };

    SystemStatus {
        time_text: format!("{:02}:{:02}", st.wHour, st.wMinute),
        date_text: format!("{} {} {:02}", weekday, month, st.wDay),
        battery_percent,
        on_ac_power,
        network_connected: false,
    }
}

#[cfg(not(windows))]
pub fn poll_system_status() -> SystemStatus {
    SystemStatus::default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{AppConfig, MonitorInfo, WindowInfo};

    #[test]
    fn layout_badge_and_truncation() {
        assert_eq!(format_layout_badge("BSP"), "BSP");
        assert_eq!(format_layout_badge("Columns"), "Cols");
        assert_eq!(format_layout_badge("Monocle"), "Monocle");
        assert_eq!(truncate_title("Short", 10), "Short");
        assert_eq!(truncate_title("Very Long Window Title", 10), "Very Lo...");
    }

    #[test]
    fn top_panel_layout_and_hit_testing() {
        let mut state = ShellRuntimeState::new(AppConfig::default());
        state.komorebi.connected = true;
        state.komorebi.focused_window = Some(WindowInfo {
            hwnd: 1,
            title: "Visual Studio Code - main.rs".to_string(),
            exe: "Code.exe".to_string(),
            rect: None,
        });
        state.komorebi.monitors.push(MonitorInfo {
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
        });

        let panel = TopPanel::new();
        let status = SystemStatus::default();
        let layout = panel.compute_layout(RectI::new(0, 0, 1920, 32), &state, &status);

        assert_eq!(layout.workspace_pills.len(), 2);
        assert_eq!(layout.layout_text, "Cols");

        // Clicking menu button toggles AppMenu
        let menu_cmd = panel.on_click(
            &layout,
            layout.menu_button.center_x(),
            layout.menu_button.center_y(),
        );
        assert_eq!(menu_cmd, Some(ShellCommand::ToggleAppMenu));

        // Clicking workspace pill 0 focuses workspace 0
        let ws_cmd = panel.on_click(
            &layout,
            layout.workspace_pills[0].rect.center_x(),
            layout.workspace_pills[0].rect.center_y(),
        );
        assert_eq!(ws_cmd, Some(ShellCommand::FocusWorkspace(0)));

        // Clicking layout badge cycles layout
        let lay_cmd = panel.on_click(
            &layout,
            layout.layout_badge.center_x(),
            layout.layout_badge.center_y(),
        );
        assert_eq!(lay_cmd, Some(ShellCommand::CycleLayout));

        // Clicking clock toggles Drawer
        let clk_cmd = panel.on_click(
            &layout,
            layout.clock_rect.center_x(),
            layout.clock_rect.center_y(),
        );
        assert_eq!(clk_cmd, Some(ShellCommand::ToggleDrawer));

        // Clicking status cluster (Wi-Fi / Bluetooth / Volume) opens Drawer
        let net_cmd = panel.on_click(
            &layout,
            layout.network_rect.center_x(),
            layout.network_rect.center_y(),
        );
        assert_eq!(net_cmd, Some(ShellCommand::ToggleDrawer));
        let bt_cmd = panel.on_click(
            &layout,
            layout.bluetooth_rect.center_x(),
            layout.bluetooth_rect.center_y(),
        );
        assert_eq!(bt_cmd, Some(ShellCommand::ToggleDrawer));
    }

    #[test]
    fn network_disconnected_when_wifi_enabled_but_not_connected() {
        let mut state = ShellRuntimeState::new(AppConfig::default());
        state.quick_settings.wifi_enabled = true;
        state.quick_settings.network_connected = false;
        state.quick_settings.airplane_mode = false;

        let panel = TopPanel::new();
        let status = SystemStatus {
            network_connected: false,
            ..SystemStatus::default()
        };
        let layout = panel.compute_layout(RectI::new(0, 0, 1920, 32), &state, &status);

        assert!(!layout.network_active);
        assert_eq!(layout.network_label, "OFF");
    }
}
