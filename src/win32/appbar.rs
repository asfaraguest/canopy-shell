use crate::state::RectI;

/// Manages an `SHAppBarMessage` registration for the top panel so Windows and komorebi
/// reserve the top bar work area.
pub struct TopAppBar {
    #[cfg(windows)]
    hwnd: windows::Win32::Foundation::HWND,
    registered: bool,
    pub rect: RectI,
}

impl TopAppBar {
    #[cfg(windows)]
    pub fn register(hwnd: windows::Win32::Foundation::HWND, monitor_rect: RectI, height: i32) -> Self {
        use windows::Win32::Foundation::{LPARAM, RECT};
        use windows::Win32::UI::Shell::{
            SHAppBarMessage, ABE_TOP, ABM_NEW, ABM_QUERYPOS, ABM_SETPOS, APPBARDATA,
        };
        use windows::Win32::UI::WindowsAndMessaging::WM_APP;

        let mut abd = APPBARDATA {
            cbSize: std::mem::size_of::<APPBARDATA>() as u32,
            hWnd: hwnd,
            uCallbackMessage: WM_APP + 1,
            uEdge: ABE_TOP,
            rc: RECT {
                left: monitor_rect.left,
                top: monitor_rect.top,
                right: monitor_rect.right,
                bottom: monitor_rect.top + height,
            },
            lParam: LPARAM(0),
        };

        let registered = unsafe { SHAppBarMessage(ABM_NEW, &mut abd) } != 0;
        if registered {
            unsafe {
                SHAppBarMessage(ABM_QUERYPOS, &mut abd);
                abd.rc.bottom = abd.rc.top + height;
                SHAppBarMessage(ABM_SETPOS, &mut abd);
            }
        }

        let rect = RectI::new(abd.rc.left, abd.rc.top, abd.rc.right, abd.rc.bottom);
        Self {
            hwnd,
            registered,
            rect,
        }
    }

    #[cfg(not(windows))]
    pub fn new_stub(monitor_rect: RectI, height: i32) -> Self {
        Self {
            registered: false,
            rect: RectI::new(
                monitor_rect.left,
                monitor_rect.top,
                monitor_rect.right,
                monitor_rect.top + height,
            ),
        }
    }

    pub fn unregister(&mut self) {
        #[cfg(windows)]
        if self.registered {
            use windows::Win32::UI::Shell::{SHAppBarMessage, ABM_REMOVE, APPBARDATA};
            let mut abd = APPBARDATA {
                cbSize: std::mem::size_of::<APPBARDATA>() as u32,
                hWnd: self.hwnd,
                ..Default::default()
            };
            unsafe {
                SHAppBarMessage(ABM_REMOVE, &mut abd);
            }
            self.registered = false;
        }
        #[cfg(not(windows))]
        {
            self.registered = false;
        }
    }
}

impl Drop for TopAppBar {
    fn drop(&mut self) {
        self.unregister();
    }
}
