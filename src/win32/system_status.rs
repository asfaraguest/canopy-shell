use std::time::{Duration, Instant};

use crate::state::{QuickSettingsState, ShellCommand};
use crate::win32::launch_shell_target;

pub const URI_WIFI: &str = "ms-settings:network-wifi";
pub const URI_BLUETOOTH: &str = "ms-settings:bluetooth";
pub const URI_AIRPLANE: &str = "ms-settings:network-airplanemode";
pub const URI_BATTERY_SAVER: &str = "ms-settings:batterysaver";
pub const URI_NIGHT_LIGHT: &str = "ms-settings:nightlight";
pub const URI_DND: &str = "ms-settings:quiethours";
pub const URI_DISPLAY: &str = "ms-settings:display";

/// Polls Windows 11 system status (battery, Wi-Fi, Bluetooth, brightness) with throttling
/// for heavier WMI/CLI queries.
pub struct SystemStatusPoller {
    last_slow_poll: Option<Instant>,
    slow_interval: Duration,
}

impl Default for SystemStatusPoller {
    fn default() -> Self {
        Self::new()
    }
}

impl SystemStatusPoller {
    pub fn new() -> Self {
        Self {
            last_slow_poll: None,
            slow_interval: Duration::from_secs(5),
        }
    }

    pub fn poll(&mut self, current: &QuickSettingsState) -> QuickSettingsState {
        let mut next = current.clone();
        poll_battery_into(&mut next);

        let should_slow_poll = self
            .last_slow_poll
            .map(|t| t.elapsed() >= self.slow_interval)
            .unwrap_or(true);

        if should_slow_poll {
            self.last_slow_poll = Some(Instant::now());
            poll_slow_sensors_into(&mut next);
        }

        next
    }
}

/// Applies a Quick Settings `ShellCommand` to `state`, dispatching Windows 11 actions/URIs.
/// Returns `true` if the command was handled as a Quick Settings command.
pub fn handle_quick_settings_command(
    state: &mut QuickSettingsState,
    cmd: &ShellCommand,
) -> bool {
    match cmd {
        ShellCommand::ToggleWifi => {
            state.wifi_enabled = !state.wifi_enabled;
            let _ = launch_shell_target(URI_WIFI, &[]);
            true
        }
        ShellCommand::ToggleBluetooth => {
            state.bluetooth_enabled = !state.bluetooth_enabled;
            let _ = launch_shell_target(URI_BLUETOOTH, &[]);
            true
        }
        ShellCommand::ToggleAirplaneMode => {
            state.airplane_mode = !state.airplane_mode;
            if state.airplane_mode {
                state.wifi_enabled = false;
                state.bluetooth_enabled = false;
            }
            let _ = launch_shell_target(URI_AIRPLANE, &[]);
            true
        }
        ShellCommand::ToggleBatterySaver => {
            state.battery_saver = !state.battery_saver;
            let _ = launch_shell_target(URI_BATTERY_SAVER, &[]);
            true
        }
        ShellCommand::ToggleNightLight => {
            state.night_light = !state.night_light;
            let _ = launch_shell_target(URI_NIGHT_LIGHT, &[]);
            true
        }
        ShellCommand::ToggleDnd => {
            state.dnd_enabled = !state.dnd_enabled;
            true
        }
        ShellCommand::SetBrightness(level) => {
            let clamped = (*level).min(100);
            state.brightness = clamped;
            set_display_brightness(clamped);
            true
        }
        ShellCommand::OpenQuickSettingsUri(uri) => {
            let _ = launch_shell_target(uri, &[]);
            true
        }
        _ => false,
    }
}

fn poll_battery_into(state: &mut QuickSettingsState) {
    #[cfg(windows)]
    {
        use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
        let mut sps = SYSTEM_POWER_STATUS::default();
        if unsafe { GetSystemPowerStatus(&mut sps) }.is_ok() {
            state.battery_charging = sps.ACLineStatus == 1;
            state.battery_percent = if sps.BatteryLifePercent <= 100 {
                Some(sps.BatteryLifePercent)
            } else {
                None
            };
            // SystemStatusFlag bit 0 indicates Battery Saver is active on Windows 10/11.
            state.battery_saver = (sps.SystemStatusFlag & 1) != 0;
        }
    }
    #[cfg(not(windows))]
    {
        let _ = state;
    }
}

fn poll_slow_sensors_into(state: &mut QuickSettingsState) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use std::process::Command;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;

        if let Ok(out) = Command::new("netsh")
            .args(["wlan", "show", "interfaces"])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
        {
            if out.status.success() {
                let text = String::from_utf8_lossy(&out.stdout);
                if let Some(ssid) = parse_netsh_ssid(&text) {
                    state.wifi_enabled = true;
                    state.wifi_label = ssid;
                } else if text.contains("disconnected") {
                    state.wifi_label = "Disconnected".to_string();
                }
            }
        }

        if let Ok(out) = Command::new("powershell")
            .args([
                "-NoProfile",
                "-Command",
                "(Get-CimInstance -Namespace root/WMI -ClassName WmiMonitorBrightness -ErrorAction SilentlyContinue | Select-Object -First 1).CurrentBrightness",
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
        {
            if out.status.success() {
                let s = String::from_utf8_lossy(&out.stdout);
                if let Ok(val) = s.trim().parse::<u8>() {
                    state.brightness = val.min(100);
                }
            }
        }
    }
    #[cfg(not(windows))]
    {
        let _ = state;
    }
}

fn set_display_brightness(level: u8) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use std::process::Command;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let script = format!(
            "(Get-WmiObject -Namespace root/WMI -Class WmiMonitorBrightnessMethods -ErrorAction SilentlyContinue | Select-Object -First 1).WmiSetBrightness(1, {level})"
        );
        let _ = Command::new("powershell")
            .args(["-NoProfile", "-Command", &script])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn();
    }
    #[cfg(not(windows))]
    {
        let _ = level;
    }
}

/// Extracts the connected SSID from `netsh wlan show interfaces` output.
pub fn parse_netsh_ssid(output: &str) -> Option<String> {
    for line in output.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("SSID") {
            let rest = rest.trim_start();
            if let Some(val) = rest.strip_prefix(':') {
                let ssid = val.trim();
                if !ssid.is_empty() {
                    return Some(ssid.to_string());
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_netsh_ssid_extracts_name() {
        let sample = "\
    Name                   : Wi-Fi
    State                  : connected
    SSID                   : CanopyNet-5G
    BSSID                  : aa:bb:cc:dd:ee:ff
";
        assert_eq!(parse_netsh_ssid(sample), Some("CanopyNet-5G".to_string()));
        assert_eq!(parse_netsh_ssid("State : disconnected"), None);
    }

    #[test]
    fn quick_settings_commands_update_state() {
        let mut qs = QuickSettingsState::default();
        assert!(handle_quick_settings_command(&mut qs, &ShellCommand::ToggleDnd));
        assert!(qs.dnd_enabled);

        assert!(handle_quick_settings_command(
            &mut qs,
            &ShellCommand::SetBrightness(150)
        ));
        assert_eq!(qs.brightness, 100);

        assert!(handle_quick_settings_command(
            &mut qs,
            &ShellCommand::ToggleAirplaneMode
        ));
        assert!(qs.airplane_mode);
        assert!(!qs.wifi_enabled);
        assert!(!qs.bluetooth_enabled);

        assert!(!handle_quick_settings_command(&mut qs, &ShellCommand::Retile));
    }
}
