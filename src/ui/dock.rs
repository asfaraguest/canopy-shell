use crate::state::{
    DockConfig, KomorebiSnapshot, PinnedApp, RectI, ShellCommand, ShellRuntimeState,
};
#[cfg(windows)]
use crate::ui::renderer::TextStyle;
use crate::ui::renderer::{hit_test, HitRegion, RectF};
#[cfg(windows)]
use crate::ui::theme::CanopyTheme;
use crate::ui::theme::{dock_rect, dock_reveal_trigger_rect, LayoutMetrics};

/// Dock hiding behavior derived from `DockConfig`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DockHideMode {
    AlwaysVisible,
    AutoHide,
    Intellihide,
}

impl DockHideMode {
    pub const fn from_config(cfg: &DockConfig) -> Self {
        if cfg.auto_hide {
            Self::AutoHide
        } else if cfg.intellihide {
            Self::Intellihide
        } else {
            Self::AlwaysVisible
        }
    }
}

/// Current visibility state of the bottom dock.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DockVisibility {
    #[default]
    Visible,
    Hidden,
}

/// Pure state machine for Dock Auto-hide & Intellihide transitions.
#[derive(Debug, Clone)]
pub struct DockVisibilityMachine {
    pub mode: DockHideMode,
    pub state: DockVisibility,
    pub hover_ticks: u32,
    pub leave_grace_ticks: u32,
    pub leave_grace_limit: u32,
}

impl Default for DockVisibilityMachine {
    fn default() -> Self {
        Self::new(DockHideMode::Intellihide)
    }
}

impl DockVisibilityMachine {
    pub const fn new(mode: DockHideMode) -> Self {
        let initial = match mode {
            DockHideMode::AlwaysVisible => DockVisibility::Visible,
            DockHideMode::AutoHide => DockVisibility::Hidden,
            DockHideMode::Intellihide => DockVisibility::Visible,
        };
        Self {
            mode,
            state: initial,
            hover_ticks: 0,
            leave_grace_ticks: 0,
            leave_grace_limit: 4,
        }
    }

    pub fn set_mode(&mut self, mode: DockHideMode) {
        if self.mode != mode {
            self.mode = mode;
            if mode == DockHideMode::AlwaysVisible {
                self.state = DockVisibility::Visible;
            }
        }
    }

    /// Advances the visibility state machine by one tick.
    ///
    /// - `cursor_in_reveal_strip`: cursor is within the bottom-edge reveal strip.
    /// - `cursor_over_dock`: cursor is currently inside the visible dock bounds.
    /// - `force_reveal`: e.g. app menu or dock context is forcing visibility.
    /// - `window_obstructs_dock`: a tiled/managed window intersects the dock area.
    pub fn step(
        &mut self,
        cursor_in_reveal_strip: bool,
        cursor_over_dock: bool,
        force_reveal: bool,
        window_obstructs_dock: bool,
    ) -> DockVisibility {
        let pointer_wants_dock = cursor_in_reveal_strip || cursor_over_dock || force_reveal;

        match self.mode {
            DockHideMode::AlwaysVisible => {
                self.state = DockVisibility::Visible;
                self.leave_grace_ticks = 0;
            }
            DockHideMode::AutoHide => {
                if pointer_wants_dock {
                    self.state = DockVisibility::Visible;
                    self.hover_ticks = self.hover_ticks.saturating_add(1);
                    self.leave_grace_ticks = 0;
                } else if self.state == DockVisibility::Visible {
                    self.leave_grace_ticks = self.leave_grace_ticks.saturating_add(1);
                    if self.leave_grace_ticks >= self.leave_grace_limit {
                        self.state = DockVisibility::Hidden;
                        self.hover_ticks = 0;
                        self.leave_grace_ticks = 0;
                    }
                }
            }
            DockHideMode::Intellihide => {
                if pointer_wants_dock || !window_obstructs_dock {
                    self.state = DockVisibility::Visible;
                    self.leave_grace_ticks = 0;
                } else if self.state == DockVisibility::Visible {
                    self.leave_grace_ticks = self.leave_grace_ticks.saturating_add(1);
                    if self.leave_grace_ticks >= self.leave_grace_limit {
                        self.state = DockVisibility::Hidden;
                        self.leave_grace_ticks = 0;
                    }
                }
            }
        }

        self.state
    }

    pub const fn is_visible(&self) -> bool {
        matches!(self.state, DockVisibility::Visible)
    }
}

/// Checks whether any window in the active workspace occupies/intersects the dock's screen rectangle.
pub fn any_window_occupies_dock(snapshot: &KomorebiSnapshot, dock_screen_rect: RectI) -> bool {
    let Some(ws) = snapshot.active_workspace() else {
        return false;
    };
    ws.windows.iter().any(|win| {
        win.rect
            .map(|r| {
                RectI::new(
                    crate::win32::to_logical(r.left),
                    crate::win32::to_logical(r.top),
                    crate::win32::to_logical(r.right),
                    crate::win32::to_logical(r.bottom),
                )
            })
            .map(|r| r.width() > 0 && r.height() > 0 && r.intersects(&dock_screen_rect))
            .unwrap_or(false)
    })
}

fn exe_basename(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}

/// Computed layout for a single dock item.
#[derive(Debug, Clone, PartialEq)]
pub struct DockItemLayout {
    pub app: PinnedApp,
    pub rect: RectF,
    pub running_count: usize,
    pub active: bool,
}

/// Complete computed layout & hit regions for the Bottom Dock.
#[derive(Debug, Clone)]
pub struct DockLayout {
    pub screen_rect: RectI,
    pub bounds: RectF,
    pub items: Vec<DockItemLayout>,
    pub hit_regions: Vec<HitRegion<ShellCommand>>,
    pub visible: bool,
}

/// Bottom Dock state and interaction handler.
#[derive(Debug, Default)]
pub struct BottomDock {
    pub visibility: DockVisibilityMachine,
    pub hovered_point: Option<(f32, f32)>,
}

impl BottomDock {
    pub fn new(config: &DockConfig) -> Self {
        Self {
            visibility: DockVisibilityMachine::new(DockHideMode::from_config(config)),
            hovered_point: None,
        }
    }

    pub fn on_mouse_move(&mut self, x: f32, y: f32) {
        self.hovered_point = Some((x, y));
    }

    pub fn on_mouse_leave(&mut self) {
        self.hovered_point = None;
    }

    /// Updates auto-hide/intellihide visibility using screen cursor coordinates.
    pub fn update_visibility(
        &mut self,
        screen: RectI,
        metrics: &LayoutMetrics,
        state: &ShellRuntimeState,
        cursor_screen: Option<(i32, i32)>,
    ) -> DockVisibility {
        self.visibility
            .set_mode(DockHideMode::from_config(&state.config.dock));

        let visible_rect = dock_rect(screen, metrics, state.config.dock.pinned_apps.len(), true);
        let reveal_strip = dock_reveal_trigger_rect(screen, metrics);

        let cursor_in_reveal = cursor_screen
            .map(|(cx, cy)| reveal_strip.contains(cx, cy))
            .unwrap_or(false);
        let cursor_over_dock = self.visibility.is_visible()
            && cursor_screen
                .map(|(cx, cy)| visible_rect.contains(cx, cy))
                .unwrap_or(false);
        let window_obstructs = any_window_occupies_dock(&state.komorebi, visible_rect);

        self.visibility.step(
            cursor_in_reveal,
            cursor_over_dock,
            state.app_menu_open,
            window_obstructs,
        )
    }

    pub fn on_click(&self, layout: &DockLayout, x: f32, y: f32) -> Option<ShellCommand> {
        if !layout.visible {
            return None;
        }
        hit_test(&layout.hit_regions, x, y)
    }

    /// Computes dock item rectangles in local dock coordinates `(0..width, 0..height)`.
    pub fn compute_layout(
        &self,
        screen: RectI,
        metrics: &LayoutMetrics,
        state: &ShellRuntimeState,
    ) -> DockLayout {
        let visible = self.visibility.is_visible();
        let apps = &state.config.dock.pinned_apps;
        let screen_rect = dock_rect(screen, metrics, apps.len(), visible);
        let w = screen_rect.width().max(64) as f32;
        let h = screen_rect.height().max(32) as f32;
        let bounds = RectF::new(0.0, 0.0, w, h);

        let mut items = Vec::with_capacity(apps.len());
        let mut hit_regions = Vec::with_capacity(apps.len());

        let icon_size = metrics.dock_icon_size as f32;
        let spacing = metrics.dock_icon_spacing as f32;
        let mut x = metrics.dock_padding_x as f32;
        let icon_y = ((h - icon_size) * 0.5 - 2.0).max(4.0);

        let focused_exe = state
            .komorebi
            .focused_window
            .as_ref()
            .map(|win| exe_basename(&win.exe).to_ascii_lowercase());

        for app in apps {
            let rect = RectF::new(x, icon_y, x + icon_size, icon_y + icon_size);
            let target_exe = exe_basename(&app.exec).to_ascii_lowercase();

            let mut running_count = 0usize;
            if let Some(mon) = state.komorebi.active_monitor() {
                for ws in &mon.workspaces {
                    for win in &ws.windows {
                        if exe_basename(&win.exe).eq_ignore_ascii_case(&target_exe) {
                            running_count += 1;
                        }
                    }
                }
            }

            let active = focused_exe
                .as_deref()
                .map(|f| f == target_exe)
                .unwrap_or(false);

            let cmd = if app.exec.eq_ignore_ascii_case("ms-settings:") {
                ShellCommand::OpenWindowsSettings
            } else {
                ShellCommand::LaunchApp {
                    exec: app.exec.clone(),
                    args: app.args.clone(),
                }
            };
            hit_regions.push(HitRegion::new(rect, cmd));
            items.push(DockItemLayout {
                app: app.clone(),
                rect,
                running_count,
                active,
            });

            x += icon_size + spacing;
        }

        DockLayout {
            screen_rect,
            bounds,
            items,
            hit_regions,
            visible,
        }
    }

    #[cfg(windows)]
    pub fn render(
        &self,
        renderer: &crate::ui::renderer::D2DRenderer,
        layout: &DockLayout,
        theme: &CanopyTheme,
    ) {
        if !layout.visible {
            return;
        }

        let p = &theme.palette;
        let is_hovered = |r: RectF| -> bool {
            self.hovered_point
                .map(|(hx, hy)| r.contains(hx, hy))
                .unwrap_or(false)
        };

        renderer.fill_rounded_rect(layout.bounds, theme.metrics.corner_radius, p.panel_bg);
        renderer.stroke_rounded_rect(layout.bounds, theme.metrics.corner_radius, p.border, 1.0);

        for item in &layout.items {
            let hovered = is_hovered(item.rect);
            let bg = if item.active {
                p.accent.with_alpha(0.32)
            } else if hovered {
                p.pill_hover
            } else {
                p.card_bg
            };
            let border = if item.active {
                Some(p.accent)
            } else if hovered {
                Some(p.border)
            } else {
                None
            };
            let label = if item.app.icon_label.is_empty() {
                item.app
                    .name
                    .chars()
                    .take(2)
                    .collect::<String>()
                    .to_ascii_uppercase()
            } else {
                item.app.icon_label.clone()
            };

            renderer.draw_badge(
                item.rect,
                theme.metrics.pill_radius,
                bg,
                border,
                &label,
                p.text_primary,
                TextStyle::Icon,
            );

            // Running indicator dots below the icon
            if item.running_count > 0 {
                let dots = item.running_count.min(3);
                let dot_y = (item.rect.bottom + 4.0).min(layout.bounds.bottom - 3.0);
                let total_w = (dots as f32 - 1.0) * 6.0;
                let start_x = item.rect.center_x() - total_w * 0.5;
                let dot_color = if item.active {
                    p.accent
                } else {
                    p.text_secondary
                };
                for i in 0..dots {
                    renderer.fill_circle(start_x + i as f32 * 6.0, dot_y, 2.2, dot_color);
                }
            }

            if hovered {
                let tip_w = (item.app.name.chars().count() as f32 * 6.5 + 14.0).max(52.0);
                let tip_left = (item.rect.center_x() - tip_w * 0.5).clamp(
                    layout.bounds.left + 4.0,
                    (layout.bounds.right - tip_w - 4.0).max(layout.bounds.left + 4.0),
                );
                let tip_rect = RectF::new(
                    tip_left,
                    layout.bounds.top + 2.0,
                    (tip_left + tip_w).min(layout.bounds.right - 4.0),
                    (layout.bounds.top + 20.0).min(layout.bounds.bottom - 2.0),
                );
                renderer.draw_badge(
                    tip_rect,
                    4.0,
                    p.surface_dark.with_alpha(0.95),
                    Some(p.border),
                    &item.app.name,
                    p.text_primary,
                    TextStyle::Small,
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{AppConfig, MonitorInfo, WindowInfo, WorkspaceInfo};

    #[test]
    fn auto_hide_state_machine_transitions() {
        let mut machine = DockVisibilityMachine::new(DockHideMode::AutoHide);
        assert_eq!(machine.state, DockVisibility::Hidden);

        // Hovering bottom edge reveals dock immediately
        assert_eq!(
            machine.step(true, false, false, false),
            DockVisibility::Visible
        );

        // Moving pointer away triggers grace ticks before hiding
        for _ in 0..(machine.leave_grace_limit - 1) {
            assert_eq!(
                machine.step(false, false, false, false),
                DockVisibility::Visible
            );
        }
        assert_eq!(
            machine.step(false, false, false, false),
            DockVisibility::Hidden
        );
    }

    #[test]
    fn intellihide_state_machine_transitions() {
        let mut machine = DockVisibilityMachine::new(DockHideMode::Intellihide);
        assert_eq!(machine.state, DockVisibility::Visible);

        // Window occupies dock area -> hides after grace ticks
        for _ in 0..(machine.leave_grace_limit - 1) {
            assert_eq!(
                machine.step(false, false, false, true),
                DockVisibility::Visible
            );
        }
        assert_eq!(
            machine.step(false, false, false, true),
            DockVisibility::Hidden
        );

        // Pointer at bottom edge reveals dock even while window occupies bottom
        assert_eq!(
            machine.step(true, false, false, true),
            DockVisibility::Visible
        );

        // Window closes / moves away -> stays visible
        assert_eq!(
            machine.step(false, false, false, false),
            DockVisibility::Visible
        );
    }

    #[test]
    fn intellihide_detects_komorebi_bottom_window_and_dock_click() {
        let mut state = ShellRuntimeState::new(AppConfig::default());
        state.komorebi.monitors.push(MonitorInfo {
            index: 0,
            name: "DISPLAY1".to_string(),
            rect: RectI::new(0, 0, 1920, 1080),
            focused: true,
            focused_workspace_index: 0,
            workspaces: vec![WorkspaceInfo {
                index: 0,
                name: "1".to_string(),
                layout: "BSP".to_string(),
                focused: true,
                occupied: true,
                window_count: 1,
                windows: vec![WindowInfo {
                    hwnd: 42,
                    title: "Files".to_string(),
                    exe: "C:\\Windows\\explorer.exe".to_string(),
                    rect: Some(RectI::new(0, 32, 960, 1080)),
                }],
            }],
        });

        let screen = RectI::new(0, 0, 1920, 1080);
        let metrics = LayoutMetrics::default();
        let vis_rect = dock_rect(screen, &metrics, 4, true);
        assert!(any_window_occupies_dock(&state.komorebi, vis_rect));

        let dock = BottomDock::new(&state.config.dock);
        let layout = dock.compute_layout(screen, &metrics, &state);
        assert_eq!(layout.items[0].running_count, 1);

        let cmd = dock.on_click(
            &layout,
            layout.items[0].rect.center_x(),
            layout.items[0].rect.center_y(),
        );
        assert_eq!(
            cmd,
            Some(ShellCommand::LaunchApp {
                exec: "explorer.exe".to_string(),
                args: vec![]
            })
        );
    }
}
