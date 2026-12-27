use crate::state::RectI;

/// Canopy Shell color in RGBA floating-point format (0.0..=1.0).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ColorRgba {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl ColorRgba {
    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    /// Creates a color from a 24-bit RGB hex literal (e.g. `0x242933`) and alpha.
    pub const fn from_hex(hex: u32, alpha: f32) -> Self {
        let r = ((hex >> 16) & 0xFF) as f32 / 255.0;
        let g = ((hex >> 8) & 0xFF) as f32 / 255.0;
        let b = (hex & 0xFF) as f32 / 255.0;
        Self { r, g, b, a: alpha }
    }

    pub const fn with_alpha(self, alpha: f32) -> Self {
        Self { a: alpha, ..self }
    }

    #[cfg(windows)]
    pub const fn to_d2d(self) -> windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F {
        windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F {
            r: self.r,
            g: self.g,
            b: self.b,
            a: self.a,
        }
    }
}

/// Visual theme mode for Canopy Shell UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemeMode {
    #[default]
    Dark,
    Light,
}

/// Windows 11 DWM backdrop style for translucent panels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BackdropStyle {
    #[default]
    Acrylic,
    Mica,
    Solid,
}

/// Canopy Shell color palette (deep slate + #5294E2 accent).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CanopyPalette {
    pub panel_bg: ColorRgba,
    pub surface_dark: ColorRgba,
    pub card_bg: ColorRgba,
    pub pill_bg: ColorRgba,
    pub pill_hover: ColorRgba,
    pub border: ColorRgba,
    pub accent: ColorRgba,
    pub accent_hover: ColorRgba,
    pub accent_pressed: ColorRgba,
    pub text_primary: ColorRgba,
    pub text_secondary: ColorRgba,
    pub text_muted: ColorRgba,
    pub success: ColorRgba,
    pub warning: ColorRgba,
    pub danger: ColorRgba,
}

impl CanopyPalette {
    pub const fn dark() -> Self {
        Self {
            panel_bg: ColorRgba::from_hex(0x242933, 0.90),
            surface_dark: ColorRgba::from_hex(0x1E222A, 0.94),
            card_bg: ColorRgba::from_hex(0x2E3440, 0.92),
            pill_bg: ColorRgba::from_hex(0x2E3440, 0.85),
            pill_hover: ColorRgba::from_hex(0x3B4252, 0.95),
            border: ColorRgba::from_hex(0x3B4252, 0.75),
            accent: ColorRgba::from_hex(0x5294E2, 1.0),
            accent_hover: ColorRgba::from_hex(0x6BA4E8, 1.0),
            accent_pressed: ColorRgba::from_hex(0x3D75B8, 1.0),
            text_primary: ColorRgba::from_hex(0xECEFF4, 1.0),
            text_secondary: ColorRgba::from_hex(0xD8DEE9, 1.0),
            text_muted: ColorRgba::from_hex(0x8F99A8, 1.0),
            success: ColorRgba::from_hex(0xA3BE8C, 1.0),
            warning: ColorRgba::from_hex(0xEBCB8B, 1.0),
            danger: ColorRgba::from_hex(0xBF616A, 1.0),
        }
    }

    pub const fn light() -> Self {
        Self {
            panel_bg: ColorRgba::from_hex(0xF5F6F7, 0.92),
            surface_dark: ColorRgba::from_hex(0xFFFFFF, 0.95),
            card_bg: ColorRgba::from_hex(0xE7E9ED, 0.92),
            pill_bg: ColorRgba::from_hex(0xE1E4E8, 0.90),
            pill_hover: ColorRgba::from_hex(0xD0D5DC, 0.95),
            border: ColorRgba::from_hex(0xCFD5DE, 0.85),
            accent: ColorRgba::from_hex(0x5294E2, 1.0),
            accent_hover: ColorRgba::from_hex(0x6BA4E8, 1.0),
            accent_pressed: ColorRgba::from_hex(0x3D75B8, 1.0),
            text_primary: ColorRgba::from_hex(0x242933, 1.0),
            text_secondary: ColorRgba::from_hex(0x3B4252, 1.0),
            text_muted: ColorRgba::from_hex(0x6C7584, 1.0),
            success: ColorRgba::from_hex(0x4F8A4B, 1.0),
            warning: ColorRgba::from_hex(0xC08A2B, 1.0),
            danger: ColorRgba::from_hex(0xBF4A54, 1.0),
        }
    }
}

/// Layout metrics for Canopy Shell surfaces.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LayoutMetrics {
    pub top_panel_height: i32,
    pub dock_height: i32,
    pub dock_margin_bottom: i32,
    pub dock_padding_x: i32,
    pub dock_icon_size: i32,
    pub dock_icon_spacing: i32,
    pub dock_reveal_strip_px: i32,
    pub drawer_width: i32,
    pub app_menu_width: i32,
    pub app_menu_height: i32,
    pub corner_radius: f32,
    pub pill_radius: f32,
}

impl Default for LayoutMetrics {
    fn default() -> Self {
        Self {
            top_panel_height: 32,
            dock_height: 52,
            dock_margin_bottom: 8,
            dock_padding_x: 12,
            dock_icon_size: 36,
            dock_icon_spacing: 10,
            dock_reveal_strip_px: 4,
            drawer_width: 340,
            app_menu_width: 420,
            app_menu_height: 520,
            corner_radius: 10.0,
            pill_radius: 6.0,
        }
    }
}

/// Combined Canopy Shell theme configuration.
#[derive(Debug, Clone, PartialEq)]
pub struct CanopyTheme {
    pub mode: ThemeMode,
    pub backdrop: BackdropStyle,
    pub palette: CanopyPalette,
    pub metrics: LayoutMetrics,
}

impl Default for CanopyTheme {
    fn default() -> Self {
        Self {
            mode: ThemeMode::Dark,
            backdrop: BackdropStyle::Acrylic,
            palette: CanopyPalette::dark(),
            metrics: LayoutMetrics::default(),
        }
    }
}

impl CanopyTheme {
    pub fn toggle_mode(&mut self) {
        self.mode = match self.mode {
            ThemeMode::Dark => {
                self.palette = CanopyPalette::light();
                ThemeMode::Light
            }
            ThemeMode::Light => {
                self.palette = CanopyPalette::dark();
                ThemeMode::Dark
            }
        };
    }

    pub fn is_dark(&self) -> bool {
        self.mode == ThemeMode::Dark
    }
}

/// Computes the Top Panel screen rectangle for a given monitor rectangle.
pub fn top_panel_rect(screen: RectI, metrics: &LayoutMetrics) -> RectI {
    RectI::new(
        screen.left,
        screen.top,
        screen.right,
        (screen.top + metrics.top_panel_height).min(screen.bottom),
    )
}

/// Computes the centered floating Bottom Dock screen rectangle.
/// When `visible` is false, returns a 1px-tall hidden strip at the very bottom edge
/// (or off-screen) so hit-testing knows it is tucked away.
pub fn dock_rect(
    screen: RectI,
    metrics: &LayoutMetrics,
    item_count: usize,
    visible: bool,
) -> RectI {
    let count = item_count.max(1) as i32;
    let content_width = metrics.dock_padding_x * 2
        + count * metrics.dock_icon_size
        + (count - 1) * metrics.dock_icon_spacing;
    let max_width = (screen.width() - 32).max(metrics.dock_icon_size + metrics.dock_padding_x * 2);
    let width = content_width.min(max_width);
    let left = screen.left + (screen.width() - width) / 2;
    let right = left + width;

    if visible {
        let bottom = screen.bottom - metrics.dock_margin_bottom;
        let top = (bottom - metrics.dock_height).max(screen.top + metrics.top_panel_height);
        RectI::new(left, top, right, bottom)
    } else {
        RectI::new(
            left,
            screen.bottom,
            right,
            screen.bottom + metrics.dock_height,
        )
    }
}

/// Computes the bottom-edge hover trigger strip used to reveal a hidden dock.
pub fn dock_reveal_trigger_rect(screen: RectI, metrics: &LayoutMetrics) -> RectI {
    let strip = metrics.dock_reveal_strip_px.max(1);
    RectI::new(
        screen.left,
        (screen.bottom - strip).max(screen.top),
        screen.right,
        screen.bottom,
    )
}

/// Computes the slide-out drawer rectangle on the right edge below the top panel.
pub fn drawer_rect(screen: RectI, metrics: &LayoutMetrics) -> RectI {
    let top = (screen.top + metrics.top_panel_height).min(screen.bottom);
    let width = metrics.drawer_width.min(screen.width());
    RectI::new(screen.right - width, top, screen.right, screen.bottom)
}

/// Computes the Canopy App Menu popup rectangle anchored below the top-left menu button.
pub fn app_menu_rect(screen: RectI, metrics: &LayoutMetrics) -> RectI {
    let margin = 8;
    let top = (screen.top + metrics.top_panel_height + margin).min(screen.bottom);
    let left = screen.left + margin;
    let width = metrics
        .app_menu_width
        .min((screen.width() - margin * 2).max(200));
    let height = metrics
        .app_menu_height
        .min((screen.bottom - top - margin).max(200));
    RectI::new(left, top, left + width, top + height)
}

/// Computes the remaining work area below the top panel.
pub fn work_area_rect(screen: RectI, metrics: &LayoutMetrics) -> RectI {
    RectI::new(
        screen.left,
        (screen.top + metrics.top_panel_height).min(screen.bottom),
        screen.right,
        screen.bottom,
    )
}

/// Applies Windows 11 DWM Acrylic/Mica backdrop, dark mode, and rounded corners to an HWND.
#[cfg(windows)]
pub fn apply_window_backdrop(
    hwnd: windows::Win32::Foundation::HWND,
    style: BackdropStyle,
    dark: bool,
    rounded: bool,
) -> windows::core::Result<()> {
    use windows::Win32::Graphics::Dwm::{
        DwmSetWindowAttribute, DWMSBT_MAINWINDOW, DWMSBT_NONE, DWMSBT_TRANSIENTWINDOW,
        DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
        DWMWCP_DONOTROUND, DWMWCP_ROUND,
    };

    unsafe {
        let dark_val: i32 = if dark { 1 } else { 0 };
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark_val as *const i32 as *const _,
            std::mem::size_of::<i32>() as u32,
        );

        let backdrop_val: i32 = match style {
            BackdropStyle::Acrylic => DWMSBT_TRANSIENTWINDOW.0,
            BackdropStyle::Mica => DWMSBT_MAINWINDOW.0,
            BackdropStyle::Solid => DWMSBT_NONE.0,
        };
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE,
            &backdrop_val as *const i32 as *const _,
            std::mem::size_of::<i32>() as u32,
        );

        let corner_val: i32 = if rounded {
            DWMWCP_ROUND.0
        } else {
            DWMWCP_DONOTROUND.0
        };
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &corner_val as *const i32 as *const _,
            std::mem::size_of::<i32>() as u32,
        );
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_color_conversion() {
        let c = ColorRgba::from_hex(0x5294E2, 0.5);
        assert!((c.r - 0x52 as f32 / 255.0).abs() < 1e-5);
        assert!((c.g - 0x94 as f32 / 255.0).abs() < 1e-5);
        assert!((c.b - 0xE2 as f32 / 255.0).abs() < 1e-5);
        assert!((c.a - 0.5).abs() < 1e-5);
    }

    #[test]
    fn theme_toggle_switches_palettes() {
        let mut theme = CanopyTheme::default();
        assert!(theme.is_dark());
        theme.toggle_mode();
        assert!(!theme.is_dark());
        assert_eq!(
            theme.palette.text_primary,
            CanopyPalette::light().text_primary
        );
        theme.toggle_mode();
        assert!(theme.is_dark());
    }

    #[test]
    fn layout_rect_calculators() {
        let screen = RectI::new(0, 0, 1920, 1080);
        let metrics = LayoutMetrics::default();

        let top = top_panel_rect(screen, &metrics);
        assert_eq!(top, RectI::new(0, 0, 1920, 32));

        let dock_vis = dock_rect(screen, &metrics, 4, true);
        assert_eq!(dock_vis.height(), 52);
        assert_eq!(dock_vis.bottom, 1080 - 8);
        // Centered horizontally: left + right == 1920
        assert_eq!(dock_vis.left + dock_vis.right, 1920);

        let dock_hid = dock_rect(screen, &metrics, 4, false);
        assert_eq!(dock_hid.top, 1080);

        let trigger = dock_reveal_trigger_rect(screen, &metrics);
        assert_eq!(trigger, RectI::new(0, 1076, 1920, 1080));

        let drawer = drawer_rect(screen, &metrics);
        assert_eq!(drawer, RectI::new(1920 - 340, 32, 1920, 1080));

        let menu = app_menu_rect(screen, &metrics);
        assert_eq!(menu, RectI::new(8, 40, 428, 560));

        let work = work_area_rect(screen, &metrics);
        assert_eq!(work, RectI::new(0, 32, 1920, 1080));
    }
}
