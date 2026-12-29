use crate::state::ShellCommand;

pub const HOTKEY_TOGGLE_DRAWER: i32 = 1;
pub const HOTKEY_FILE_MANAGER: i32 = 2;
pub const HOTKEY_EMERGENCY_EXIT: i32 = 3;

/// Maps a `WM_HOTKEY` identifier to a `ShellCommand`.
pub fn command_for_hotkey(id: i32) -> Option<ShellCommand> {
    match id {
        HOTKEY_TOGGLE_DRAWER => Some(ShellCommand::ToggleDrawer),
        HOTKEY_FILE_MANAGER => Some(ShellCommand::OpenFileManager),
        HOTKEY_EMERGENCY_EXIT => Some(ShellCommand::EmergencyExit),
        _ => None,
    }
}

/// Registers global shell hotkeys (Win+A, Win+E, Ctrl+Alt+Shift+R) for the given window.
#[cfg(windows)]
pub fn register_shell_hotkeys(hwnd: windows::Win32::Foundation::HWND) -> Vec<i32> {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        RegisterHotKey, HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN,
    };

    let bindings: [(i32, HOT_KEY_MODIFIERS, u32); 3] = [
        (HOTKEY_TOGGLE_DRAWER, MOD_WIN | MOD_NOREPEAT, b'A' as u32),
        (HOTKEY_FILE_MANAGER, MOD_WIN | MOD_NOREPEAT, b'E' as u32),
        (
            HOTKEY_EMERGENCY_EXIT,
            MOD_CONTROL | MOD_ALT | MOD_SHIFT | MOD_NOREPEAT,
            b'R' as u32,
        ),
    ];

    let mut registered = Vec::new();
    for (id, mods, vk) in bindings {
        let mut ok = unsafe { RegisterHotKey(hwnd, id, mods, vk) }.is_ok();
        if !ok && id != HOTKEY_EMERGENCY_EXIT {
            // Win+A / Win+E belong to Explorer: fall back to Ctrl+Alt+Shift+A / E.
            let alt = MOD_CONTROL | MOD_ALT | MOD_SHIFT | MOD_NOREPEAT;
            ok = unsafe { RegisterHotKey(hwnd, id, alt, vk) }.is_ok();
        }
        if ok {
            registered.push(id);
        } else {
            eprintln!("canopy-shell: RegisterHotKey failed for id={id}");
        }
    }
    registered
}

/// Unregisters previously registered global shell hotkeys.
#[cfg(windows)]
pub fn unregister_shell_hotkeys(hwnd: windows::Win32::Foundation::HWND, ids: &[i32]) {
    use windows::Win32::UI::Input::KeyboardAndMouse::UnregisterHotKey;
    for &id in ids {
        let _ = unsafe { UnregisterHotKey(hwnd, id) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hotkey_mapping() {
        assert_eq!(
            command_for_hotkey(HOTKEY_TOGGLE_DRAWER),
            Some(ShellCommand::ToggleDrawer)
        );
        assert_eq!(
            command_for_hotkey(HOTKEY_FILE_MANAGER),
            Some(ShellCommand::OpenFileManager)
        );
        assert_eq!(
            command_for_hotkey(HOTKEY_EMERGENCY_EXIT),
            Some(ShellCommand::EmergencyExit)
        );
        assert_eq!(command_for_hotkey(999), None);
    }
}
