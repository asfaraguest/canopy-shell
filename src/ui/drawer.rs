use crate::state::{NotificationItem, RectI, ShellCommand, ShellRuntimeState};
use crate::ui::renderer::{hit_test, HitRegion, RectF};
#[cfg(windows)]
use crate::ui::renderer::{TextAlign, TextStyle};
use crate::ui::theme::{CanopyTheme, ThemeMode};

/// Returns true if `year` is a Gregorian leap year.
pub const fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0)
}

/// Returns the number of days in `month` (1..=12) for `year`.
pub const fn days_in_month(year: i32, month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap_year(year) {
                29
            } else {
                28
            }
        }
        _ => 30,
    }
}

/// Returns the day of week for a Gregorian date (`0 = Sunday .. 6 = Saturday`)
/// using Tomohiko Sakamoto's algorithm.
pub const fn weekday_of_date(year: i32, month: u8, day: u8) -> u8 {
    const T: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let y = if month < 3 { year - 1 } else { year };
    let m = (month as usize).saturating_sub(1);
    let m_off = if m < 12 { T[m] } else { 0 };
    let w = (y + y / 4 - y / 100 + y / 400 + m_off + day as i32) % 7;
    if w < 0 {
        (w + 7) as u8
    } else {
        w as u8
    }
}

pub const fn month_name(month: u8) -> &'static str {
    match month {
        1 => "January",
        2 => "February",
        3 => "March",
        4 => "April",
        5 => "May",
        6 => "June",
        7 => "July",
        8 => "August",
        9 => "September",
        10 => "October",
        11 => "November",
        12 => "December",
        _ => "Month",
    }
}

/// A single cell in the 6x7 (42-cell) calendar grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CalendarCell {
    pub day: u8,
    pub in_current_month: bool,
    pub is_today: bool,
}

/// Builds a 42-cell (6 rows x 7 columns, Sunday-first) calendar grid for `(year, month)`.
pub fn build_month_grid(year: i32, month: u8, today: Option<(i32, u8, u8)>) -> Vec<CalendarCell> {
    let first_wd = weekday_of_date(year, month, 1) as usize;
    let cur_days = days_in_month(year, month);

    let (prev_y, prev_m) = if month == 1 {
        (year - 1, 12)
    } else {
        (year, month - 1)
    };
    let prev_days = days_in_month(prev_y, prev_m);

    let mut cells = Vec::with_capacity(42);

    // Leading days from previous month
    for i in 0..first_wd {
        let day = prev_days - (first_wd as u8 - 1 - i as u8);
        cells.push(CalendarCell {
            day,
            in_current_month: false,
            is_today: false,
        });
    }

    // Current month days
    for d in 1..=cur_days {
        let is_today = today == Some((year, month, d));
        cells.push(CalendarCell {
            day: d,
            in_current_month: true,
            is_today,
        });
    }

    // Trailing days from next month
    let mut next_day = 1u8;
    while cells.len() < 42 {
        cells.push(CalendarCell {
            day: next_day,
            in_current_month: false,
            is_today: false,
        });
        next_day += 1;
    }

    cells
}

/// Internal or shell-level actions triggered by clicking inside the slide-out drawer.
#[derive(Debug, Clone, PartialEq)]
pub enum DrawerHitAction {
    Command(ShellCommand),
    PrevMonth,
    NextMonth,
    ToggleTheme,
    VolumeSlider,
    BrightnessSlider,
    DismissNotification(u64),
}

/// Result of handling a click inside the slide-out drawer.
#[derive(Debug, Clone, PartialEq)]
pub struct DrawerClickOutcome {
    pub command: Option<ShellCommand>,
    pub theme_toggled: bool,
}

#[derive(Debug, Clone)]
pub struct DrawerToggleItem {
    pub rect: RectF,
    pub label: String,
    pub active: bool,
}

#[derive(Debug, Clone)]
pub struct DrawerNotificationLayout {
    pub card_rect: RectF,
    pub dismiss_rect: RectF,
    pub item: NotificationItem,
}

#[derive(Debug, Clone)]
pub struct DrawerLayout {
    pub bounds: RectF,
    pub header_rect: RectF,
    pub close_rect: RectF,
    pub prev_month_rect: RectF,
    pub next_month_rect: RectF,
    pub month_title_rect: RectF,
    pub month_title: String,
    pub calendar_cells: Vec<(RectF, CalendarCell)>,
    pub volume_label_rect: RectF,
    pub volume_mute_rect: RectF,
    pub volume_slider_rect: RectF,
    pub volume_value: f32,
    pub muted: bool,
    pub brightness_label_rect: RectF,
    pub brightness_slider_rect: RectF,
    pub brightness_value: u8,
    pub quick_tiles: Vec<DrawerToggleItem>,
    pub toggles: Vec<DrawerToggleItem>,
    pub status_rect: RectF,
    pub status_text: String,
    pub notifications: Vec<DrawerNotificationLayout>,
    pub overflow_notifications: usize,
    pub hit_regions: Vec<HitRegion<DrawerHitAction>>,
}

/// Canopy Slide-out Drawer state.
#[derive(Debug, Clone)]
pub struct DrawerPanel {
    pub display_year: i32,
    pub display_month: u8,
    pub today: (i32, u8, u8),
    pub hovered_point: Option<(f32, f32)>,
    pub dragging_volume: bool,
    pub dragging_brightness: bool,
}

impl Default for DrawerPanel {
    fn default() -> Self {
        let today = current_date_ymd();
        Self {
            display_year: today.0,
            display_month: today.1,
            today,
            hovered_point: None,
            dragging_volume: false,
            dragging_brightness: false,
        }
    }
}

impl DrawerPanel {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn prev_month(&mut self) {
        if self.display_month == 1 {
            self.display_month = 12;
            self.display_year -= 1;
        } else {
            self.display_month -= 1;
        }
    }

    pub fn next_month(&mut self) {
        if self.display_month == 12 {
            self.display_month = 1;
            self.display_year += 1;
        } else {
            self.display_month += 1;
        }
    }

    pub fn refresh_today(&mut self) {
        self.today = current_date_ymd();
    }

    pub fn on_mouse_move(&mut self, layout: &DrawerLayout, x: f32, y: f32) -> Option<ShellCommand> {
        self.hovered_point = Some((x, y));
        if self.dragging_volume {
            let v = slider_value_from_x(layout.volume_slider_rect, x);
            return Some(ShellCommand::SetMasterVolume(v));
        }
        if self.dragging_brightness {
            let b = brightness_from_x(layout.brightness_slider_rect, x);
            return Some(ShellCommand::SetBrightness(b));
        }
        None
    }

    pub fn on_mouse_up(&mut self) {
        self.dragging_volume = false;
        self.dragging_brightness = false;
    }

    pub fn is_dragging(&self) -> bool {
        self.dragging_volume || self.dragging_brightness
    }

    pub fn cancel_drag(&mut self) {
        self.dragging_volume = false;
        self.dragging_brightness = false;
    }

    pub fn on_mouse_down(
        &mut self,
        layout: &DrawerLayout,
        x: f32,
        y: f32,
        theme: &mut CanopyTheme,
        notifications: &mut Vec<NotificationItem>,
    ) -> DrawerClickOutcome {
        let mut outcome = DrawerClickOutcome {
            command: None,
            theme_toggled: false,
        };

        match hit_test(&layout.hit_regions, x, y) {
            Some(DrawerHitAction::Command(cmd)) => {
                outcome.command = Some(cmd);
            }
            Some(DrawerHitAction::PrevMonth) => self.prev_month(),
            Some(DrawerHitAction::NextMonth) => self.next_month(),
            Some(DrawerHitAction::ToggleTheme) => {
                theme.toggle_mode();
                outcome.theme_toggled = true;
            }
            Some(DrawerHitAction::VolumeSlider) => {
                self.dragging_volume = true;
                let v = slider_value_from_x(layout.volume_slider_rect, x);
                outcome.command = Some(ShellCommand::SetMasterVolume(v));
            }
            Some(DrawerHitAction::BrightnessSlider) => {
                self.dragging_brightness = true;
                let b = brightness_from_x(layout.brightness_slider_rect, x);
                outcome.command = Some(ShellCommand::SetBrightness(b));
            }
            Some(DrawerHitAction::DismissNotification(id)) => {
                notifications.retain(|n| n.id != id);
            }
            None => {}
        }

        outcome
    }

    /// Computes slide-out drawer layout in local sidebar coordinates `(0..width, 0..height)`.
    pub fn compute_layout(
        &self,
        panel_rect: RectI,
        state: &ShellRuntimeState,
        theme: &CanopyTheme,
    ) -> DrawerLayout {
        let w = panel_rect.width().max(260) as f32;
        let h = panel_rect.height().max(400) as f32;
        let bounds = RectF::new(0.0, 0.0, w, h);
        let pad = 14.0;
        let inner_w = w - pad * 2.0;
        let mut hit_regions = Vec::new();
        let mut y = pad;

        // Header
        let header_rect = RectF::new(pad, y, w - pad - 32.0, y + 26.0);
        let close_rect = RectF::new(w - pad - 26.0, y, w - pad, y + 26.0);
        hit_regions.push(HitRegion::new(
            close_rect,
            DrawerHitAction::Command(ShellCommand::SetDrawerOpen(false)),
        ));
        y += 34.0;

        // Calendar Card
        let prev_month_rect = RectF::new(pad, y, pad + 26.0, y + 24.0);
        let next_month_rect = RectF::new(w - pad - 26.0, y, w - pad, y + 24.0);
        let month_title_rect = RectF::new(
            prev_month_rect.right + 4.0,
            y,
            next_month_rect.left - 4.0,
            y + 24.0,
        );
        hit_regions.push(HitRegion::new(prev_month_rect, DrawerHitAction::PrevMonth));
        hit_regions.push(HitRegion::new(next_month_rect, DrawerHitAction::NextMonth));
        let month_title = format!("{} {}", month_name(self.display_month), self.display_year);
        y += 30.0;

        // Weekday header + 6x7 grid
        y += 18.0; // space for Su Mo Tu We Th Fr Sa
        let cell_w = inner_w / 7.0;
        let cell_h = 22.0;
        let grid = build_month_grid(self.display_year, self.display_month, Some(self.today));
        let mut calendar_cells = Vec::with_capacity(42);
        for (idx, cell) in grid.into_iter().enumerate() {
            let row = (idx / 7) as f32;
            let col = (idx % 7) as f32;
            let rect = RectF::new(
                pad + col * cell_w + 2.0,
                y + row * cell_h + 1.0,
                pad + (col + 1.0) * cell_w - 2.0,
                y + (row + 1.0) * cell_h - 1.0,
            );
            calendar_cells.push((rect, cell));
        }
        y += 6.0 * cell_h + 10.0;

        // Windows 11 Quick Settings Tile Grid (2x4)
        let qs = &state.quick_settings;
        let tile_w = (inner_w - 8.0) * 0.5;
        let tile_h = 32.0;
        let wifi_title = if qs.wifi_label.is_empty() {
            "Wi-Fi".to_string()
        } else {
            qs.wifi_label.clone()
        };
        let quick_defs = [
            (
                wifi_title,
                qs.wifi_enabled && !qs.airplane_mode,
                DrawerHitAction::Command(ShellCommand::ToggleWifi),
            ),
            (
                "Bluetooth".to_string(),
                qs.bluetooth_enabled && !qs.airplane_mode,
                DrawerHitAction::Command(ShellCommand::ToggleBluetooth),
            ),
            (
                "Airplane".to_string(),
                qs.airplane_mode,
                DrawerHitAction::Command(ShellCommand::ToggleAirplaneMode),
            ),
            (
                "Bat Saver".to_string(),
                qs.battery_saver,
                DrawerHitAction::Command(ShellCommand::ToggleBatterySaver),
            ),
            (
                "Night Light".to_string(),
                qs.night_light,
                DrawerHitAction::Command(ShellCommand::ToggleNightLight),
            ),
            (
                "Do Not Disturb".to_string(),
                qs.dnd_enabled,
                DrawerHitAction::Command(ShellCommand::ToggleDnd),
            ),
            (
                if state.komorebi.paused {
                    "Resume WM".to_string()
                } else {
                    "Pause WM".to_string()
                },
                state.komorebi.paused,
                DrawerHitAction::Command(ShellCommand::TogglePause),
            ),
            (
                "All Settings".to_string(),
                false,
                DrawerHitAction::Command(ShellCommand::OpenWindowsSettings),
            ),
        ];

        let mut quick_tiles = Vec::with_capacity(8);
        for (i, (label, active, action)) in quick_defs.into_iter().enumerate() {
            let row = (i / 2) as f32;
            let col = (i % 2) as f32;
            let rect = RectF::new(
                pad + col * (tile_w + 8.0),
                y + row * (tile_h + 6.0),
                pad + col * (tile_w + 8.0) + tile_w,
                y + row * (tile_h + 6.0) + tile_h,
            );
            hit_regions.push(HitRegion::new(rect, action));
            quick_tiles.push(DrawerToggleItem {
                rect,
                label,
                active,
            });
        }
        y += 4.0 * (tile_h + 6.0) + 6.0;

        // Audio / Master Volume Section
        let volume_label_rect = RectF::new(pad, y, w - pad - 68.0, y + 20.0);
        let volume_mute_rect = RectF::new(w - pad - 62.0, y, w - pad, y + 20.0);
        hit_regions.push(HitRegion::new(
            volume_mute_rect,
            DrawerHitAction::Command(ShellCommand::ToggleMute),
        ));
        y += 22.0;

        let volume_slider_rect = RectF::new(pad, y, w - pad, y + 20.0);
        hit_regions.push(HitRegion::new(
            volume_slider_rect,
            DrawerHitAction::VolumeSlider,
        ));
        y += 26.0;

        // Display Brightness Slider Section
        let brightness_label_rect = RectF::new(pad, y, w - pad, y + 20.0);
        y += 22.0;
        let brightness_slider_rect = RectF::new(pad, y, w - pad, y + 20.0);
        hit_regions.push(HitRegion::new(
            brightness_slider_rect,
            DrawerHitAction::BrightnessSlider,
        ));
        y += 28.0;

        // Canopy / Komorebi Quick Utilities (1x2 row)
        let toggle_w = (inner_w - 8.0) * 0.5;
        let toggle_h = 30.0;
        let toggle_defs = [
            (
                "Retile WM",
                false,
                DrawerHitAction::Command(ShellCommand::Retile),
            ),
            (
                if theme.mode == ThemeMode::Dark {
                    "Dark Theme"
                } else {
                    "Light Theme"
                },
                theme.mode == ThemeMode::Light,
                DrawerHitAction::ToggleTheme,
            ),
        ];

        let mut toggles = Vec::with_capacity(2);
        for (col, (label, active, action)) in toggle_defs.into_iter().enumerate() {
            let col = col as f32;
            let rect = RectF::new(
                pad + col * (toggle_w + 8.0),
                y,
                pad + col * (toggle_w + 8.0) + toggle_w,
                y + toggle_h,
            );
            hit_regions.push(HitRegion::new(rect, action));
            toggles.push(DrawerToggleItem {
                rect,
                label: label.to_string(),
                active,
            });
        }
        y += toggle_h + 10.0;

        // Komorebi Status Bar
        let status_rect = RectF::new(pad, y, w - pad, y + 28.0);
        let status_text = if state.komorebi.connected {
            let ws_name = state
                .komorebi
                .active_workspace()
                .map(|ws| ws.name.as_str())
                .unwrap_or("1");
            format!("komorebi: connected · WS {}", ws_name)
        } else {
            "komorebi: waiting for pipe...".to_string()
        };
        y += 36.0;

        // Notification Cards
        let mut notifications = Vec::new();
        let mut overflow_notifications = 0usize;
        for (idx, item) in state.notifications.iter().enumerate() {
            if y + 66.0 > h - pad - 18.0 {
                overflow_notifications = state.notifications.len().saturating_sub(idx);
                break;
            }
            let card_rect = RectF::new(pad, y, w - pad, y + 64.0);
            let dismiss_rect = RectF::new(
                card_rect.right - 24.0,
                y + 6.0,
                card_rect.right - 6.0,
                y + 24.0,
            );
            hit_regions.push(HitRegion::new(
                dismiss_rect,
                DrawerHitAction::DismissNotification(item.id),
            ));
            notifications.push(DrawerNotificationLayout {
                card_rect,
                dismiss_rect,
                item: item.clone(),
            });
            y += 72.0;
        }

        DrawerLayout {
            bounds,
            header_rect,
            close_rect,
            prev_month_rect,
            next_month_rect,
            month_title_rect,
            month_title,
            calendar_cells,
            volume_label_rect,
            volume_mute_rect,
            volume_slider_rect,
            volume_value: state.master_volume.clamp(0.0, 1.0),
            muted: state.muted,
            brightness_label_rect,
            brightness_slider_rect,
            brightness_value: state.quick_settings.brightness.min(100),
            quick_tiles,
            toggles,
            status_rect,
            status_text,
            notifications,
            overflow_notifications,
            hit_regions,
        }
    }

    #[cfg(windows)]
    pub fn render(
        &self,
        renderer: &crate::ui::renderer::D2DRenderer,
        layout: &DrawerLayout,
        theme: &CanopyTheme,
    ) {
        let p = &theme.palette;
        let is_hovered = |r: RectF| -> bool {
            self.hovered_point
                .map(|(hx, hy)| r.contains(hx, hy))
                .unwrap_or(false)
        };

        renderer.fill_rect(layout.bounds, p.surface_dark);
        renderer.fill_rect(
            RectF::new(
                layout.bounds.left,
                layout.bounds.top,
                layout.bounds.left + 1.0,
                layout.bounds.bottom,
            ),
            p.border,
        );

        // Header
        renderer.draw_text(
            "Quick Panel",
            layout.header_rect,
            p.text_primary,
            TextStyle::Title,
            TextAlign::Left,
        );
        renderer.draw_badge(
            layout.close_rect,
            theme.metrics.pill_radius,
            if is_hovered(layout.close_rect) {
                p.pill_hover
            } else {
                p.pill_bg
            },
            None,
            "X",
            p.text_secondary,
            TextStyle::Small,
        );

        // Calendar month navigation
        renderer.draw_badge(
            layout.prev_month_rect,
            theme.metrics.pill_radius,
            if is_hovered(layout.prev_month_rect) {
                p.pill_hover
            } else {
                p.pill_bg
            },
            None,
            "<",
            p.text_primary,
            TextStyle::Small,
        );
        renderer.draw_text(
            &layout.month_title,
            layout.month_title_rect,
            p.text_primary,
            TextStyle::BodyBold,
            TextAlign::Center,
        );
        renderer.draw_badge(
            layout.next_month_rect,
            theme.metrics.pill_radius,
            if is_hovered(layout.next_month_rect) {
                p.pill_hover
            } else {
                p.pill_bg
            },
            None,
            ">",
            p.text_primary,
            TextStyle::Small,
        );

        // Weekday labels
        const WEEKDAYS: [&str; 7] = ["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"];
        let pad = 14.0;
        let cell_w = (layout.bounds.width() - pad * 2.0) / 7.0;
        let wd_y = layout.month_title_rect.bottom + 6.0;
        for (i, wd) in WEEKDAYS.iter().enumerate() {
            let r = RectF::new(
                pad + i as f32 * cell_w,
                wd_y,
                pad + (i + 1) as f32 * cell_w,
                wd_y + 18.0,
            );
            renderer.draw_text(wd, r, p.text_muted, TextStyle::Small, TextAlign::Center);
        }

        // Calendar cells
        for (rect, cell) in &layout.calendar_cells {
            if cell.is_today {
                renderer.fill_rounded_rect(*rect, 5.0, p.accent);
            }
            let col = if cell.is_today {
                p.text_primary
            } else if cell.in_current_month {
                p.text_secondary
            } else {
                p.text_muted.with_alpha(0.45)
            };
            let day_str = cell.day.to_string();
            renderer.draw_text(&day_str, *rect, col, TextStyle::Small, TextAlign::Center);
        }

        // Windows 11 Quick Settings Tile Grid
        for t in &layout.quick_tiles {
            let bg = if t.active {
                p.accent
            } else if is_hovered(t.rect) {
                p.pill_hover
            } else {
                p.card_bg
            };
            renderer.draw_badge(
                t.rect,
                theme.metrics.pill_radius,
                bg,
                Some(if t.active { p.accent_hover } else { p.border }),
                &t.label,
                p.text_primary,
                TextStyle::Small,
            );
        }

        // Volume section
        let vol_pct = (layout.volume_value.clamp(0.0, 1.0) * 100.0).round() as u32;
        let vol_title = format!("Master Volume · {}%", vol_pct.min(100));
        renderer.draw_text(
            &vol_title,
            layout.volume_label_rect,
            p.text_primary,
            TextStyle::BodyBold,
            TextAlign::Left,
        );
        renderer.draw_badge(
            layout.volume_mute_rect,
            theme.metrics.pill_radius,
            if layout.muted {
                p.danger.with_alpha(0.35)
            } else {
                p.pill_bg
            },
            Some(if layout.muted { p.danger } else { p.border }),
            if layout.muted { "Muted" } else { "Mute" },
            p.text_primary,
            TextStyle::Small,
        );
        renderer.draw_slider(
            layout.volume_slider_rect,
            if layout.muted {
                0.0
            } else {
                layout.volume_value.clamp(0.0, 1.0)
            },
            p.card_bg,
            p.accent,
            p.text_primary,
        );

        // Brightness section
        let bright_pct = layout.brightness_value.min(100);
        let bright_title = format!("Brightness · {}%", bright_pct);
        renderer.draw_text(
            &bright_title,
            layout.brightness_label_rect,
            p.text_primary,
            TextStyle::BodyBold,
            TextAlign::Left,
        );
        renderer.draw_slider(
            layout.brightness_slider_rect,
            bright_pct as f32 / 100.0,
            p.card_bg,
            p.accent,
            p.text_primary,
        );

        // Quick Toggles
        for t in &layout.toggles {
            let bg = if t.active {
                p.accent
            } else if is_hovered(t.rect) {
                p.pill_hover
            } else {
                p.card_bg
            };
            renderer.draw_badge(
                t.rect,
                theme.metrics.pill_radius,
                bg,
                Some(p.border),
                &t.label,
                p.text_primary,
                TextStyle::Small,
            );
        }

        // Status card
        renderer.draw_badge(
            layout.status_rect,
            theme.metrics.pill_radius,
            p.card_bg,
            Some(p.border),
            &layout.status_text,
            p.text_secondary,
            TextStyle::Small,
        );

        // Notification cards
        for n in &layout.notifications {
            renderer.fill_rounded_rect(n.card_rect, theme.metrics.pill_radius, p.card_bg);
            renderer.stroke_rounded_rect(n.card_rect, theme.metrics.pill_radius, p.border, 1.0);
            let title_r = RectF::new(
                n.card_rect.left + 10.0,
                n.card_rect.top + 6.0,
                n.dismiss_rect.left - 4.0,
                n.card_rect.top + 24.0,
            );
            let body_r = RectF::new(
                n.card_rect.left + 10.0,
                n.card_rect.top + 24.0,
                n.card_rect.right - 10.0,
                n.card_rect.bottom - 6.0,
            );
            renderer.draw_text(
                &n.item.title,
                title_r,
                p.text_primary,
                TextStyle::BodyBold,
                TextAlign::Left,
            );
            renderer.draw_text(
                &n.item.body,
                body_r,
                p.text_secondary,
                TextStyle::Small,
                TextAlign::Left,
            );
            renderer.draw_badge(
                n.dismiss_rect,
                4.0,
                if is_hovered(n.dismiss_rect) {
                    p.pill_hover
                } else {
                    p.pill_bg
                },
                None,
                "x",
                p.text_muted,
                TextStyle::Small,
            );
        }

        if layout.overflow_notifications > 0 {
            let more_rect = RectF::new(
                pad,
                layout.bounds.bottom - 22.0,
                layout.bounds.right - pad,
                layout.bounds.bottom - 4.0,
            );
            let more_text = format!("+{} more notifications", layout.overflow_notifications);
            renderer.draw_text(
                &more_text,
                more_rect,
                p.text_muted,
                TextStyle::Small,
                TextAlign::Center,
            );
        }
    }
}

fn slider_value_from_x(rect: RectF, x: f32) -> f32 {
    if rect.width() <= 0.0 {
        return 0.0;
    }
    ((x - rect.left) / rect.width()).clamp(0.0, 1.0)
}

pub fn brightness_from_x(rect: RectF, x: f32) -> u8 {
    (slider_value_from_x(rect, x) * 100.0).round() as u8
}

#[cfg(windows)]
fn current_date_ymd() -> (i32, u8, u8) {
    use windows::Win32::Foundation::SYSTEMTIME;
    #[link(name = "kernel32")]
    extern "system" {
        fn GetLocalTime(lp_system_time: *mut SYSTEMTIME);
    }
    let mut st = SYSTEMTIME::default();
    unsafe { GetLocalTime(&mut st) };
    (st.wYear as i32, st.wMonth as u8, st.wDay as u8)
}

#[cfg(not(windows))]
fn current_date_ymd() -> (i32, u8, u8) {
    (2026, 12, 27)
}

/// Windows Core Audio (`IAudioEndpointVolume`) controller for Master Volume & Mute.
#[cfg(windows)]
pub struct WindowsAudioEndpoint {
    endpoint: Option<windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume>,
    com_initialized: bool,
}

#[cfg(windows)]
impl WindowsAudioEndpoint {
    pub fn new() -> windows::core::Result<Self> {
        use windows::Win32::Foundation::{RPC_E_CHANGED_MODE, S_FALSE, S_OK};
        use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};

        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let com_initialized = hr == S_OK || hr == S_FALSE;
        if hr.is_err() && hr != RPC_E_CHANGED_MODE {
            return Err(windows::core::Error::from(hr));
        }

        let mut instance = Self {
            endpoint: None,
            com_initialized,
        };
        instance.refresh()?;
        Ok(instance)
    }

    pub fn refresh(&mut self) -> windows::core::Result<()> {
        use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
        use windows::Win32::Media::Audio::{
            eMultimedia, eRender, IMMDeviceEnumerator, MMDeviceEnumerator,
        };
        use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};

        unsafe {
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let device = enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia)?;
            let endpoint: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None)?;
            self.endpoint = Some(endpoint);
        }
        Ok(())
    }

    pub fn get_volume_and_mute(&mut self) -> windows::core::Result<(f32, bool)> {
        if self.endpoint.is_none() {
            self.refresh()?;
        }
        let res = self.read_inner();
        if res.is_err() {
            self.refresh()?;
            return self.read_inner();
        }
        res
    }

    fn read_inner(&self) -> windows::core::Result<(f32, bool)> {
        let ep = self
            .endpoint
            .as_ref()
            .ok_or_else(windows::core::Error::empty)?;
        unsafe {
            let vol = ep.GetMasterVolumeLevelScalar()?;
            let muted = ep.GetMute()?.as_bool();
            Ok((vol.clamp(0.0, 1.0), muted))
        }
    }

    pub fn set_volume(&mut self, level: f32) -> windows::core::Result<()> {
        let clamped = level.clamp(0.0, 1.0);
        if self.endpoint.is_none() {
            self.refresh()?;
        }
        let first = self
            .endpoint
            .as_ref()
            .ok_or_else(windows::core::Error::empty)
            .and_then(|ep| unsafe { ep.SetMasterVolumeLevelScalar(clamped, std::ptr::null()) });
        if first.is_err() {
            self.refresh()?;
            if let Some(ep) = self.endpoint.as_ref() {
                return unsafe { ep.SetMasterVolumeLevelScalar(clamped, std::ptr::null()) };
            }
        }
        first
    }

    pub fn set_mute(&mut self, mute: bool) -> windows::core::Result<()> {
        if self.endpoint.is_none() {
            self.refresh()?;
        }
        let first = self
            .endpoint
            .as_ref()
            .ok_or_else(windows::core::Error::empty)
            .and_then(|ep| unsafe { ep.SetMute(mute, std::ptr::null()) });
        if first.is_err() {
            self.refresh()?;
            if let Some(ep) = self.endpoint.as_ref() {
                return unsafe { ep.SetMute(mute, std::ptr::null()) };
            }
        }
        first
    }
}

#[cfg(windows)]
impl Drop for WindowsAudioEndpoint {
    fn drop(&mut self) {
        self.endpoint = None;
        if self.com_initialized {
            unsafe {
                windows::Win32::System::Com::CoUninitialize();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::AppConfig;

    #[test]
    fn calendar_date_math_and_grid() {
        assert!(is_leap_year(2024));
        assert!(!is_leap_year(2025));
        assert!(is_leap_year(2000));
        assert!(!is_leap_year(1900));

        assert_eq!(days_in_month(2024, 2), 29);
        assert_eq!(days_in_month(2025, 2), 28);
        assert_eq!(days_in_month(2026, 12), 31);

        // 2026-12-27 is Sunday (0)
        assert_eq!(weekday_of_date(2026, 12, 27), 0);
        // 2026-12-01 is Tuesday (2)
        assert_eq!(weekday_of_date(2026, 12, 1), 2);

        let grid = build_month_grid(2026, 12, Some((2026, 12, 27)));
        assert_eq!(grid.len(), 42);
        // First two cells are Nov 29, Nov 30
        assert_eq!(grid[0].day, 29);
        assert!(!grid[0].in_current_month);
        assert_eq!(grid[2].day, 1);
        assert!(grid[2].in_current_month);
        // Dec 27 is at index 2 + 26 = 28
        assert!(grid[28].is_today);
        assert_eq!(grid[28].day, 27);
    }

    #[test]
    fn drawer_month_navigation_and_toggles() {
        let mut drawer = DrawerPanel {
            display_year: 2026,
            display_month: 1,
            today: (2026, 1, 15),
            hovered_point: None,
            dragging_volume: false,
            dragging_brightness: false,
        };
        drawer.prev_month();
        assert_eq!((drawer.display_year, drawer.display_month), (2025, 12));
        drawer.next_month();
        assert_eq!((drawer.display_year, drawer.display_month), (2026, 1));

        let mut state = ShellRuntimeState::new(AppConfig::default());
        let mut theme = CanopyTheme::default();
        let layout = drawer.compute_layout(RectI::new(0, 0, 340, 1000), &state, &theme);

        // Click theme toggle (index 1 in utility row)
        let toggle_rect = layout.toggles[1].rect;
        let outcome = drawer.on_mouse_down(
            &layout,
            toggle_rect.center_x(),
            toggle_rect.center_y(),
            &mut theme,
            &mut state.notifications,
        );
        assert!(outcome.theme_toggled);
        assert_eq!(theme.mode, ThemeMode::Light);
    }

    #[test]
    fn drawer_quick_settings_tiles_and_brightness_slider() {
        let mut drawer = DrawerPanel::new();
        let mut state = ShellRuntimeState::new(AppConfig::default());
        let mut theme = CanopyTheme::default();
        let layout = drawer.compute_layout(RectI::new(0, 0, 340, 1000), &state, &theme);

        assert_eq!(layout.quick_tiles.len(), 8);

        let expected_cmds = [
            ShellCommand::ToggleWifi,
            ShellCommand::ToggleBluetooth,
            ShellCommand::ToggleAirplaneMode,
            ShellCommand::ToggleBatterySaver,
            ShellCommand::ToggleNightLight,
            ShellCommand::ToggleDnd,
            ShellCommand::TogglePause,
            ShellCommand::OpenWindowsSettings,
        ];
        for (tile, expected) in layout.quick_tiles.iter().zip(expected_cmds.iter()) {
            let outcome = drawer.on_mouse_down(
                &layout,
                tile.rect.center_x(),
                tile.rect.center_y(),
                &mut theme,
                &mut state.notifications,
            );
            assert_eq!(outcome.command.as_ref(), Some(expected));
        }

        // Brightness slider math: left -> 0, center -> 50, right -> 100
        let b_rect = layout.brightness_slider_rect;
        assert_eq!(brightness_from_x(b_rect, b_rect.left - 10.0), 0);
        assert_eq!(brightness_from_x(b_rect, b_rect.center_x()), 50);
        assert_eq!(brightness_from_x(b_rect, b_rect.right + 10.0), 100);

        let b_outcome = drawer.on_mouse_down(
            &layout,
            b_rect.center_x(),
            b_rect.center_y(),
            &mut theme,
            &mut state.notifications,
        );
        assert_eq!(b_outcome.command, Some(ShellCommand::SetBrightness(50)));
        drawer.on_mouse_up();
    }
}
