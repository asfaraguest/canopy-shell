use crate::state::RectI;
#[cfg(windows)]
use crate::ui::theme::ColorRgba;

/// Floating-point rectangle in DIPs / pixels for Direct2D drawing and hit-testing.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct RectF {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl RectF {
    pub const fn new(left: f32, top: f32, right: f32, bottom: f32) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }

    pub const fn from_rect_i(r: RectI) -> Self {
        Self {
            left: r.left as f32,
            top: r.top as f32,
            right: r.right as f32,
            bottom: r.bottom as f32,
        }
    }

    pub const fn width(&self) -> f32 {
        self.right - self.left
    }

    pub const fn height(&self) -> f32 {
        self.bottom - self.top
    }

    pub const fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }

    pub const fn inset(&self, dx: f32, dy: f32) -> Self {
        Self {
            left: self.left + dx,
            top: self.top + dy,
            right: self.right - dx,
            bottom: self.bottom - dy,
        }
    }

    pub const fn center_x(&self) -> f32 {
        (self.left + self.right) * 0.5
    }

    pub const fn center_y(&self) -> f32 {
        (self.top + self.bottom) * 0.5
    }

    #[cfg(windows)]
    pub const fn to_d2d(self) -> windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F {
        windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F {
            left: self.left,
            top: self.top,
            right: self.right,
            bottom: self.bottom,
        }
    }
}

/// Logical typography styles used across Canopy UI surfaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextStyle {
    #[default]
    Body,
    BodyBold,
    Small,
    Title,
    Icon,
}

/// Horizontal text alignment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextAlign {
    #[default]
    Left,
    Center,
    Right,
}

/// Generic hit-test region pairing a screen/local rectangle with an action payload.
#[derive(Debug, Clone, PartialEq)]
pub struct HitRegion<T> {
    pub rect: RectF,
    pub action: T,
}

impl<T> HitRegion<T> {
    pub const fn new(rect: RectF, action: T) -> Self {
        Self { rect, action }
    }
}

/// Finds the topmost (last-registered) hit region containing `(x, y)`.
pub fn hit_test<T: Clone>(regions: &[HitRegion<T>], x: f32, y: f32) -> Option<T> {
    regions
        .iter()
        .rev()
        .find(|r| r.rect.contains(x, y))
        .map(|r| r.action.clone())
}

/// Direct2D1 + DirectWrite hardware-accelerated renderer for Windows 11.
#[cfg(windows)]
pub struct D2DRenderer {
    d2d_factory: windows::Win32::Graphics::Direct2D::ID2D1Factory,
    dwrite_factory: windows::Win32::Graphics::DirectWrite::IDWriteFactory,
    target_hwnd: Option<windows::Win32::Foundation::HWND>,
    target_dpi: f32,
    target: Option<windows::Win32::Graphics::Direct2D::ID2D1HwndRenderTarget>,
    brush: Option<windows::Win32::Graphics::Direct2D::ID2D1SolidColorBrush>,
    fmt_body: windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    fmt_body_bold: windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    fmt_small: windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    fmt_title: windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    fmt_icon: windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
}

#[cfg(windows)]
impl D2DRenderer {
    pub fn new() -> windows::core::Result<Self> {
        use windows::core::w;
        use windows::Win32::Graphics::Direct2D::{
            D2D1CreateFactory, ID2D1Factory, D2D1_FACTORY_TYPE_SINGLE_THREADED,
        };
        use windows::Win32::Graphics::DirectWrite::{
            DWriteCreateFactory, IDWriteFactory, DWRITE_FACTORY_TYPE_SHARED,
            DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_BOLD,
            DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_WORD_WRAPPING_NO_WRAP,
        };

        unsafe {
            let d2d_factory: ID2D1Factory =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let dwrite_factory: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;

            let make_fmt = |family, weight, size: f32| -> windows::core::Result<_> {
                let fmt = dwrite_factory.CreateTextFormat(
                    family,
                    None,
                    weight,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    size,
                    w!("en-us"),
                )?;
                let _ = fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
                let _ = fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
                Ok(fmt)
            };

            let fmt_body = make_fmt(w!("Segoe UI"), DWRITE_FONT_WEIGHT_NORMAL, 13.0)?;
            let fmt_body_bold = make_fmt(w!("Segoe UI"), DWRITE_FONT_WEIGHT_SEMI_BOLD, 13.0)?;
            let fmt_small = make_fmt(w!("Segoe UI"), DWRITE_FONT_WEIGHT_NORMAL, 11.0)?;
            let fmt_title = make_fmt(w!("Segoe UI"), DWRITE_FONT_WEIGHT_BOLD, 15.0)?;
            let fmt_icon = make_fmt(w!("Cascadia Mono"), DWRITE_FONT_WEIGHT_SEMI_BOLD, 13.0)?;

            Ok(Self {
                d2d_factory,
                dwrite_factory,
                target_hwnd: None,
                target_dpi: 96.0,
                target: None,
                brush: None,
                fmt_body,
                fmt_body_bold,
                fmt_small,
                fmt_title,
                fmt_icon,
            })
        }
    }

    pub fn ensure_target(
        &mut self,
        hwnd: windows::Win32::Foundation::HWND,
        width: u32,
        height: u32,
    ) -> windows::core::Result<()> {
        use windows::Win32::Graphics::Direct2D::Common::{
            D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT, D2D_SIZE_U,
        };
        use windows::Win32::Graphics::Direct2D::{
            D2D1_HWND_RENDER_TARGET_PROPERTIES, D2D1_PRESENT_OPTIONS_NONE,
            D2D1_RENDER_TARGET_PROPERTIES,
        };
        use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;

        #[link(name = "user32")]
        extern "system" {
            fn GetDpiForWindow(hwnd: windows::Win32::Foundation::HWND) -> u32;
        }

        let raw_dpi = unsafe { GetDpiForWindow(hwnd) };
        let dpi = if raw_dpi > 0 { raw_dpi as f32 } else { 96.0 };

        if let Some(target) = &self.target {
            if self.target_hwnd == Some(hwnd) {
                if (self.target_dpi - dpi).abs() > f32::EPSILON {
                    unsafe {
                        target.SetDpi(dpi, dpi);
                    }
                    self.target_dpi = dpi;
                }
                return Ok(());
            }
        }
        if self.target_hwnd != Some(hwnd) {
            self.target = None;
            self.brush = None;
            self.target_hwnd = None;
        }

        let props = D2D1_RENDER_TARGET_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            ..Default::default()
        };
        let hwnd_props = D2D1_HWND_RENDER_TARGET_PROPERTIES {
            hwnd,
            pixelSize: D2D_SIZE_U {
                width: ((width as f32 * dpi / 96.0).round() as u32).max(1),
                height: ((height as f32 * dpi / 96.0).round() as u32).max(1),
            },
            presentOptions: D2D1_PRESENT_OPTIONS_NONE,
        };

        unsafe {
            let target = self
                .d2d_factory
                .CreateHwndRenderTarget(&props, &hwnd_props)?;
            target.SetDpi(dpi, dpi);
            let brush =
                target.CreateSolidColorBrush(&ColorRgba::from_hex(0xFFFFFF, 1.0).to_d2d(), None)?;
            self.target_hwnd = Some(hwnd);
            self.target_dpi = dpi;
            self.target = Some(target);
            self.brush = Some(brush);
        }

        Ok(())
    }

    pub fn resize(&mut self, width: u32, height: u32) -> windows::core::Result<()> {
        use windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_U;
        if let Some(target) = &self.target {
            unsafe {
                target.Resize(&D2D_SIZE_U {
                    width: width.max(1),
                    height: height.max(1),
                })?;
            }
        }
        Ok(())
    }

    pub fn begin_draw(&self, clear_color: ColorRgba) {
        if let Some(target) = &self.target {
            unsafe {
                target.BeginDraw();
                target.Clear(Some(&clear_color.to_d2d()));
            }
        }
    }

    pub fn end_draw(&mut self) -> windows::core::Result<()> {
        if let Some(target) = &self.target {
            let res = unsafe { target.EndDraw(None, None) };
            if let Err(err) = res {
                // D2DERR_RECREATE_TARGET = 0x8899000C
                if err.code().0 as u32 == 0x8899000C {
                    self.target = None;
                    self.brush = None;
                    self.target_hwnd = None;
                }
                return Err(err);
            }
        }
        Ok(())
    }

    fn set_brush_color(&self, color: ColorRgba) {
        if let Some(brush) = &self.brush {
            unsafe {
                brush.SetColor(&color.to_d2d());
            }
        }
    }

    pub fn fill_rect(&self, rect: RectF, color: ColorRgba) {
        if let (Some(target), Some(brush)) = (&self.target, &self.brush) {
            self.set_brush_color(color);
            unsafe {
                target.FillRectangle(&rect.to_d2d(), brush);
            }
        }
    }

    pub fn fill_rounded_rect(&self, rect: RectF, radius: f32, color: ColorRgba) {
        use windows::Win32::Graphics::Direct2D::D2D1_ROUNDED_RECT;
        if let (Some(target), Some(brush)) = (&self.target, &self.brush) {
            self.set_brush_color(color);
            let rr = D2D1_ROUNDED_RECT {
                rect: rect.to_d2d(),
                radiusX: radius,
                radiusY: radius,
            };
            unsafe {
                target.FillRoundedRectangle(&rr, brush);
            }
        }
    }

    pub fn stroke_rounded_rect(
        &self,
        rect: RectF,
        radius: f32,
        color: ColorRgba,
        stroke_width: f32,
    ) {
        use windows::Win32::Graphics::Direct2D::D2D1_ROUNDED_RECT;
        if let (Some(target), Some(brush)) = (&self.target, &self.brush) {
            self.set_brush_color(color);
            let rr = D2D1_ROUNDED_RECT {
                rect: rect.to_d2d(),
                radiusX: radius,
                radiusY: radius,
            };
            unsafe {
                target.DrawRoundedRectangle(&rr, brush, stroke_width, None);
            }
        }
    }

    pub fn fill_circle(&self, cx: f32, cy: f32, radius: f32, color: ColorRgba) {
        use windows::Win32::Graphics::Direct2D::Common::D2D_POINT_2F;
        use windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE;
        if let (Some(target), Some(brush)) = (&self.target, &self.brush) {
            self.set_brush_color(color);
            let ellipse = D2D1_ELLIPSE {
                point: D2D_POINT_2F { x: cx, y: cy },
                radiusX: radius,
                radiusY: radius,
            };
            unsafe {
                target.FillEllipse(&ellipse, brush);
            }
        }
    }

    pub fn draw_text(
        &self,
        text: &str,
        rect: RectF,
        color: ColorRgba,
        style: TextStyle,
        align: TextAlign,
    ) {
        use windows::Win32::Graphics::Direct2D::D2D1_DRAW_TEXT_OPTIONS_CLIP;
        use windows::Win32::Graphics::DirectWrite::{
            DWRITE_MEASURING_MODE_NATURAL, DWRITE_TEXT_ALIGNMENT_CENTER,
            DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING,
        };

        let (Some(target), Some(brush)) = (&self.target, &self.brush) else {
            return;
        };

        let fmt = match style {
            TextStyle::Body => &self.fmt_body,
            TextStyle::BodyBold => &self.fmt_body_bold,
            TextStyle::Small => &self.fmt_small,
            TextStyle::Title => &self.fmt_title,
            TextStyle::Icon => &self.fmt_icon,
        };

        let dwrite_align = match align {
            TextAlign::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
            TextAlign::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
            TextAlign::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
        };

        let wide: Vec<u16> = text.encode_utf16().collect();
        self.set_brush_color(color);
        unsafe {
            let _ = fmt.SetTextAlignment(dwrite_align);
            target.DrawText(
                &wide,
                fmt,
                &rect.to_d2d(),
                brush,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_badge(
        &self,
        rect: RectF,
        radius: f32,
        bg: ColorRgba,
        border: Option<ColorRgba>,
        text: &str,
        text_color: ColorRgba,
        style: TextStyle,
    ) {
        self.fill_rounded_rect(rect, radius, bg);
        if let Some(border_color) = border {
            self.stroke_rounded_rect(rect, radius, border_color, 1.0);
        }
        let text_rect = if rect.width() >= 12.0 {
            rect.inset(6.0, 0.0)
        } else {
            rect
        };
        self.draw_text(text, text_rect, text_color, style, TextAlign::Center);
    }

    pub fn draw_slider(
        &self,
        rect: RectF,
        value: f32,
        track_color: ColorRgba,
        fill_color: ColorRgba,
        thumb_color: ColorRgba,
    ) {
        let clamped = value.clamp(0.0, 1.0);
        let track_h = 6.0;
        let cy = rect.center_y();
        let track_rect = RectF::new(
            rect.left,
            cy - track_h * 0.5,
            rect.right,
            cy + track_h * 0.5,
        );
        self.fill_rounded_rect(track_rect, track_h * 0.5, track_color);

        if clamped > 0.0 {
            let fill_w = (rect.width() * clamped).max(track_h);
            let fill_rect = RectF::new(
                rect.left,
                track_rect.top,
                (rect.left + fill_w).min(rect.right),
                track_rect.bottom,
            );
            self.fill_rounded_rect(fill_rect, track_h * 0.5, fill_color);
        }

        let thumb_x = rect.left + rect.width() * clamped;
        self.fill_circle(thumb_x, cy, 7.0, thumb_color);
    }

    /// Reference to the underlying DirectWrite factory if callers need custom metrics.
    pub fn dwrite_factory(&self) -> &windows::Win32::Graphics::DirectWrite::IDWriteFactory {
        &self.dwrite_factory
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rect_f_operations_and_hit_test() {
        let r1 = RectF::new(10.0, 10.0, 100.0, 40.0);
        let r2 = RectF::new(50.0, 10.0, 150.0, 40.0);
        assert!(r1.contains(10.0, 10.0));
        assert!(!r1.contains(100.0, 40.0));

        let regions = vec![HitRegion::new(r1, "first"), HitRegion::new(r2, "second")];
        // Overlapping point (60, 20) returns topmost ("second")
        assert_eq!(hit_test(&regions, 60.0, 20.0), Some("second"));
        assert_eq!(hit_test(&regions, 20.0, 20.0), Some("first"));
        assert_eq!(hit_test(&regions, 5.0, 5.0), None);
    }
}
