pub mod appbar;
pub mod desktop_window;
pub mod system_status;

use crate::state::RectI;

#[cfg(windows)]
#[link(name = "user32")]
extern "system" {
    fn SetProcessDPIAware() -> i32;
    fn GetDpiForSystem() -> u32;
}

/// Call once, before creating any window.
pub fn enable_dpi_awareness() {
    #[cfg(windows)]
    unsafe {
        SetProcessDPIAware();
    }
}

/// System scale factor (1.0 = 96 DPI).
pub fn dpi_scale() -> f32 {
    #[cfg(windows)]
    {
        unsafe { GetDpiForSystem() }.max(96) as f32 / 96.0
    }
    #[cfg(not(windows))]
    {
        1.0
    }
}

pub fn to_physical(v: i32) -> i32 {
    (v as f32 * dpi_scale()).round() as i32
}

pub fn to_logical(v: i32) -> i32 {
    (v as f32 / dpi_scale()).round() as i32
}

/// Returns the primary monitor bounds in 96-DPI units.
pub fn primary_monitor_rect() -> RectI {
    #[cfg(windows)]
    {
        use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};
        let w = unsafe { GetSystemMetrics(SM_CXSCREEN) };
        let h = unsafe { GetSystemMetrics(SM_CYSCREEN) };
        RectI::new(0, 0, to_logical(w).max(800), to_logical(h).max(600))
    }
    #[cfg(not(windows))]
    {
        RectI::new(0, 0, 1920, 1080)
    }
}

/// TrueShell safety net: drops the per-user shell override and starts Explorer.
#[cfg(windows)]
pub fn fall_back_to_explorer() {
    use windows::core::w;
    use windows::Win32::System::Registry::{RegDeleteKeyValueW, HKEY_CURRENT_USER};

    unsafe {
        let _ = RegDeleteKeyValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows NT\\CurrentVersion\\Winlogon"),
            w!("Shell"),
        );
    }
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".to_string());
    let _ = std::process::Command::new(std::path::Path::new(&windir).join("explorer.exe")).spawn();
}

/// Validates that a string contains no embedded NUL (`\0`) bytes.
pub fn validate_no_nul(s: &str, field: &str) -> Result<(), String> {
    if s.contains('\0') {
        return Err(format!("{field} contains an embedded NUL byte"));
    }
    Ok(())
}

/// Quotes a single argument for Windows `CommandLineToArgvW` / `ShellExecuteW` semantics.
pub fn quote_windows_arg(arg: &str) -> String {
    if !arg.is_empty() && !arg.chars().any(|c| c == ' ' || c == '\t' || c == '"') {
        return arg.to_string();
    }

    let mut out = String::with_capacity(arg.len() + 2);
    out.push('"');
    let mut backslashes = 0usize;
    for ch in arg.chars() {
        if ch == '\\' {
            backslashes += 1;
        } else if ch == '"' {
            for _ in 0..(backslashes * 2 + 1) {
                out.push('\\');
            }
            out.push('"');
            backslashes = 0;
        } else {
            for _ in 0..backslashes {
                out.push('\\');
            }
            backslashes = 0;
            out.push(ch);
        }
    }
    for _ in 0..(backslashes * 2) {
        out.push('\\');
    }
    out.push('"');
    out
}

/// Formats an argument slice into a safely quoted Windows parameter string.
pub fn format_windows_args(args: &[String]) -> Result<String, String> {
    let mut quoted = Vec::with_capacity(args.len());
    for (idx, arg) in args.iter().enumerate() {
        validate_no_nul(arg, &format!("args[{idx}]"))?;
        quoted.push(quote_windows_arg(arg));
    }
    Ok(quoted.join(" "))
}

/// Launches an executable or shell URI (`ms-settings:`, `explorer.exe`, etc.).
pub fn launch_shell_target(exec: &str, args: &[String]) -> Result<(), String> {
    validate_no_nul(exec, "exec")?;
    let params_joined = format_windows_args(args)?;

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
            return Err(format!(
                "ShellExecuteW failed for '{}' (code {:?})",
                exec, res.0
            ));
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = params_joined;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_embedded_nul() {
        assert!(launch_shell_target("notepad\0.exe", &[]).is_err());
        assert!(launch_shell_target("notepad.exe", &["bad\0arg".to_string()]).is_err());
    }

    #[test]
    fn quotes_spaces_and_quotes_in_args() {
        assert_eq!(quote_windows_arg("simple"), "simple");
        assert_eq!(quote_windows_arg("hello world"), "\"hello world\"");
        assert_eq!(quote_windows_arg("a\"b"), "\"a\\\"b\"");
        assert_eq!(quote_windows_arg("C:\\My Dir\\"), "\"C:\\My Dir\\\\\"");
    }
}
