pub mod appbar;
pub mod desktop_window;
pub mod system_status;

use crate::state::RectI;

/// Returns the primary monitor bounds in screen coordinates.
pub fn primary_monitor_rect() -> RectI {
    #[cfg(windows)]
    {
        use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};
        let w = unsafe { GetSystemMetrics(SM_CXSCREEN) };
        let h = unsafe { GetSystemMetrics(SM_CYSCREEN) };
        RectI::new(0, 0, w.max(800), h.max(600))
    }
    #[cfg(not(windows))]
    {
        RectI::new(0, 0, 1920, 1080)
    }
}

/// Launches an executable or shell URI (`ms-settings:`, `explorer.exe`, etc.).
pub fn launch_shell_target(exec: &str, args: &[String]) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::UI::Shell::ShellExecuteW;
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

        let op: Vec<u16> = OsStr::new("open")
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let file: Vec<u16> = OsStr::new(exec)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let params_joined = args.join(" ");
        let params: Vec<u16> = OsStr::new(&params_joined)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();

        let params_ptr = if args.is_empty() {
            PCWSTR::null()
        } else {
            PCWSTR(params.as_ptr())
        };

        let res = unsafe {
            ShellExecuteW(
                None,
                PCWSTR(op.as_ptr()),
                PCWSTR(file.as_ptr()),
                params_ptr,
                PCWSTR::null(),
                SW_SHOWNORMAL,
            )
        };
        if (res.0 as isize) <= 32 {
            return Err(format!("ShellExecuteW failed for '{}' (code {:?})", exec, res.0));
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = (exec, args);
        Ok(())
    }
}
