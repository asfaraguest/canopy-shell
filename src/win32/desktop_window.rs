use crate::state::ShellMode;

/// RAII guard for HybridOverlay mode: hides the Windows taskbar and desktop icons
/// on creation, and restores them on drop or explicit `restore()`.
pub struct HybridShellGuard {
    active: bool,
}

impl HybridShellGuard {
    pub fn enter(mode: ShellMode) -> Self {
        let active = mode == ShellMode::HybridOverlay;
        if active {
            // A leftover marker means the last run never restored: keep its original value.
            let was_hidden = read_marker().unwrap_or_else(desktop_icons_hidden);
            write_marker(was_hidden);
            set_windows_taskbar_visible(false);
            set_desktop_icons_visible(false);
        } else {
            restore_if_stale();
        }
        Self { active }
    }

    pub fn restore(&mut self) {
        if self.active {
            force_restore();
            self.active = false;
        }
    }
}

impl Drop for HybridShellGuard {
    fn drop(&mut self) {
        self.restore();
    }
}

fn marker_path() -> std::path::PathBuf {
    crate::config::default_config_path().with_file_name("hidden.marker")
}

fn read_marker() -> Option<bool> {
    std::fs::read_to_string(marker_path())
        .ok()
        .map(|s| s.trim() == "1")
}

fn write_marker(icons_were_hidden: bool) {
    let path = marker_path();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(path, if icons_were_hidden { "1" } else { "0" });
}

/// Shows the taskbar and puts desktop icons back to their original setting.
pub fn force_restore() {
    let was_hidden = read_marker().unwrap_or(false);
    set_windows_taskbar_visible(true);
    set_desktop_icons_visible(!was_hidden);
    let _ = std::fs::remove_file(marker_path());
}

/// Restores only if an earlier run left the marker behind.
pub fn restore_if_stale() {
    if read_marker().is_some() {
        force_restore();
    }
}

fn desktop_icons_hidden() -> bool {
    #[cfg(windows)]
    {
        use windows::Win32::UI::Shell::{SHGetSetSettings, SHELLSTATEA, SSF_HIDEICONS};
        let mut state = SHELLSTATEA::default();
        unsafe { SHGetSetSettings(Some(&mut state), SSF_HIDEICONS, false) };
        let bits = state._bitfield1;
        bits & (1 << 12) != 0
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Shows or hides the Windows primary (`Shell_TrayWnd`) and secondary (`Shell_SecondaryTrayWnd`) taskbars.
pub fn set_windows_taskbar_visible(visible: bool) {
    #[cfg(windows)]
    {
        use windows::core::w;
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{
            FindWindowExW, FindWindowW, ShowWindow, SW_HIDE, SW_SHOWNA,
        };

        let cmd = if visible { SW_SHOWNA } else { SW_HIDE };
        unsafe {
            if let Ok(primary) = FindWindowW(w!("Shell_TrayWnd"), None) {
                if !primary.is_invalid() {
                    let _ = ShowWindow(primary, cmd);
                }
            }

            let mut sec = HWND::default();
            loop {
                match FindWindowExW(None, sec, w!("Shell_SecondaryTrayWnd"), None) {
                    Ok(found) if !found.is_invalid() => {
                        let _ = ShowWindow(found, cmd);
                        sec = found;
                    }
                    _ => break,
                }
            }
        }
    }
    #[cfg(not(windows))]
    {
        let _ = visible;
    }
}

/// Shows or hides Windows desktop icons via `SHGetSetSettings(SSF_HIDEICONS)`.
pub fn set_desktop_icons_visible(visible: bool) {
    #[cfg(windows)]
    {
        use windows::Win32::UI::Shell::{SHGetSetSettings, SHELLSTATEA, SSF_HIDEICONS};

        let mut state = SHELLSTATEA::default();
        // Bit 12 (0x1000) in SHELLSTATEA._bitfield1 corresponds to fHideIcons.
        // Setting bset = true writes fHideIcons to the shell state.
        if !visible {
            state._bitfield1 |= 1 << 12;
        }
        unsafe {
            SHGetSetSettings(Some(&mut state), SSF_HIDEICONS, true);
        }
    }
    #[cfg(not(windows))]
    {
        let _ = visible;
    }
}

#[cfg(windows)]
pub mod win_impl {
    use windows::core::{w, PCWSTR};
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::Graphics::Dwm::{
        DwmSetWindowAttribute, DWMSBT_TRANSIENTWINDOW, DWMWA_SYSTEMBACKDROP_TYPE,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, PostQuitMessage, RegisterClassExW, SetWindowPos,
        ShowWindow, CS_HREDRAW, CS_VREDRAW, HWND_BOTTOM, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
        SW_SHOWNOACTIVATE, WINDOWPOS, WM_DESTROY, WM_ERASEBKGND, WM_WINDOWPOSCHANGING, WNDCLASSEXW,
        WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
    };

    use crate::state::RectI;

    const DESKTOP_LAYER_CLASS: PCWSTR = w!("CanopyDesktopLayerWnd");

    /// Creates a borderless desktop-layer window pinned to `HWND_BOTTOM` that survives Win+D.
    pub fn create_desktop_layer_window(rect: RectI) -> Result<HWND, String> {
        unsafe {
            let hinstance = GetModuleHandleW(None).map_err(|e| e.to_string())?;
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(desktop_layer_wndproc),
                hInstance: hinstance.into(),
                lpszClassName: DESKTOP_LAYER_CLASS,
                ..Default::default()
            };
            RegisterClassExW(&wc);

            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                DESKTOP_LAYER_CLASS,
                w!("Canopy Desktop Layer"),
                WS_POPUP,
                rect.left,
                rect.top,
                rect.width(),
                rect.height(),
                None,
                None,
                hinstance,
                None,
            )
            .map_err(|e| e.to_string())?;

            // Request Windows 11 Acrylic backdrop on the desktop layer if supported.
            let backdrop = DWMSBT_TRANSIENTWINDOW.0;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_SYSTEMBACKDROP_TYPE,
                &backdrop as *const i32 as *const _,
                std::mem::size_of::<i32>() as u32,
            );

            let _ = SetWindowPos(
                hwnd,
                HWND_BOTTOM,
                rect.left,
                rect.top,
                rect.width(),
                rect.height(),
                SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
            );
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            Ok(hwnd)
        }
    }

    unsafe extern "system" fn desktop_layer_wndproc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_WINDOWPOSCHANGING => {
                // Pin to HWND_BOTTOM so Win+D or focus changes never raise this layer over apps.
                if lparam.0 != 0 {
                    let wp = &mut *(lparam.0 as *mut WINDOWPOS);
                    wp.hwndInsertAfter = HWND_BOTTOM;
                }
                LRESULT(0)
            }
            WM_ERASEBKGND => LRESULT(1),
            WM_DESTROY => {
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}
