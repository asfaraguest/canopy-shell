use crate::state::RectI;

/// Callback message ID sent by Windows Shell to the registered AppBar window (`WM_APP + 1`).
pub const APPBAR_CALLBACK_MSG: u32 = 0x8000 + 1;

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
    pub fn register(
        hwnd: windows::Win32::Foundation::HWND,
        monitor_rect: RectI,
        height: i32,
    ) -> Self {
        use windows::Win32::Foundation::{LPARAM, RECT};
        use windows::Win32::UI::Shell::{SHAppBarMessage, ABE_TOP, ABM_NEW, APPBARDATA};

        let mut abd = APPBARDATA {
            cbSize: std::mem::size_of::<APPBARDATA>() as u32,
            hWnd: hwnd,
            uCallbackMessage: APPBAR_CALLBACK_MSG,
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
        let mut bar = Self {
            hwnd,
            registered,
            rect: RectI::new(
                monitor_rect.left,
                monitor_rect.top,
                monitor_rect.right,
                monitor_rect.top + height,
            ),
        };
        if registered {
            bar.rect = bar.update_pos(monitor_rect, height);
        }
        bar
    }

    #[cfg(windows)]
    pub fn update_pos(&mut self, monitor_rect: RectI, height: i32) -> RectI {
        use crate::win32::{to_logical, to_physical};
        use windows::Win32::Foundation::{LPARAM, RECT};
        use windows::Win32::UI::Shell::{
            SHAppBarMessage, ABE_TOP, ABM_QUERYPOS, ABM_SETPOS, APPBARDATA,
        };

        if !self.registered {
            self.rect = RectI::new(
                monitor_rect.left,
                monitor_rect.top,
                monitor_rect.right,
                monitor_rect.top + height,
            );
            return self.rect;
        }

        let mut abd = APPBARDATA {
            cbSize: std::mem::size_of::<APPBARDATA>() as u32,
            hWnd: self.hwnd,
            uCallbackMessage: APPBAR_CALLBACK_MSG,
            uEdge: ABE_TOP,
            rc: RECT {
                left: to_physical(monitor_rect.left),
                top: to_physical(monitor_rect.top),
                right: to_physical(monitor_rect.right),
                bottom: to_physical(monitor_rect.top + height),
            },
            lParam: LPARAM(0),
        };

        unsafe {
            SHAppBarMessage(ABM_QUERYPOS, &mut abd);
            abd.rc.bottom = abd.rc.top + to_physical(height);
            SHAppBarMessage(ABM_SETPOS, &mut abd);
        }
        self.rect = RectI::new(
            to_logical(abd.rc.left),
            to_logical(abd.rc.top),
            to_logical(abd.rc.right),
            to_logical(abd.rc.bottom),
        );
        self.rect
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
