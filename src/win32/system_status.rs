use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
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

#[derive(Debug, Default)]
struct PollerShared {
    state: QuickSettingsState,
    brightness_generation: u64,
}

fn apply_polled_snapshot(
    shared: &mut PollerShared,
    polled: QuickSettingsState,
    polled_generation: u64,
) {
    shared.state.battery_percent = polled.battery_percent;
    shared.state.battery_charging = polled.battery_charging;
    shared.state.battery_saver = polled.battery_saver;
    shared.state.network_connected = polled.network_connected;
    shared.state.wifi_enabled = polled.wifi_enabled;
    shared.state.wifi_label = polled.wifi_label;
    if shared.brightness_generation == polled_generation {
        shared.state.brightness = polled.brightness;
    }
}

/// Background-threaded Windows 11 system status poller and debounced brightness controller.
/// The UI thread reads `poll()` without blocking on WMI or `netsh` subprocesses.
pub struct SystemStatusPoller {
    shared: Arc<Mutex<PollerShared>>,
    stop_flag: Arc<AtomicBool>,
    brightness_tx: Option<mpsc::Sender<u8>>,
}

impl Default for SystemStatusPoller {
    fn default() -> Self {
        Self::new()
    }
}

impl SystemStatusPoller {
    pub fn new() -> Self {
        let shared = Arc::new(Mutex::new(PollerShared::default()));
        let stop_flag = Arc::new(AtomicBool::new(false));
        let (brightness_tx, brightness_rx) = mpsc::channel::<u8>();

        let poll_shared = Arc::clone(&shared);
        let poll_stop = Arc::clone(&stop_flag);
        let _ = thread::Builder::new()
            .name("canopy-status-poller".to_string())
            .spawn(move || {
                let mut last_slow: Option<Instant> = None;
                let slow_interval = Duration::from_secs(5);
                while !poll_stop.load(Ordering::Relaxed) {
                    let (mut next, start_gen) = poll_shared
                        .lock()
                        .map(|g| (g.state.clone(), g.brightness_generation))
                        .unwrap_or_default();

                    poll_battery_into(&mut next);
                    let do_slow = last_slow
                        .map(|t| t.elapsed() >= slow_interval)
                        .unwrap_or(true);
                    if do_slow {
                        last_slow = Some(Instant::now());
                        poll_slow_sensors_into(&mut next);
                    }

                    if let Ok(mut guard) = poll_shared.lock() {
                        apply_polled_snapshot(&mut guard, next, start_gen);
                    }

                    thread::sleep(Duration::from_millis(500));
                }
            });

        let bright_stop = Arc::clone(&stop_flag);
        let _ = thread::Builder::new()
            .name("canopy-brightness-worker".to_string())
            .spawn(move || {
                while !bright_stop.load(Ordering::Relaxed) {
                    let mut latest = match brightness_rx.recv_timeout(Duration::from_millis(250)) {
                        Ok(val) => val,
                        Err(mpsc::RecvTimeoutError::Timeout) => continue,
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    };
                    // Debounce ~80 ms so rapid slider drags coalesce into one CIM call.
                    thread::sleep(Duration::from_millis(80));
                    while let Ok(newer) = brightness_rx.try_recv() {
                        latest = newer;
                    }
                    if bright_stop.load(Ordering::Relaxed) {
                        break;
                    }
                    apply_display_brightness_cim(latest);
                }
            });

        Self {
            shared,
            stop_flag,
            brightness_tx: Some(brightness_tx),
        }
    }

    /// Non-blocking read of the latest polled `QuickSettingsState`.
    /// Merges hardware-polled fields into `current` without overwriting UI-only toggles.
    pub fn poll(&self, current: &QuickSettingsState) -> QuickSettingsState {
        let mut next = current.clone();
        if let Ok(guard) = self.shared.try_lock() {
            next.battery_percent = guard.state.battery_percent;
            next.battery_charging = guard.state.battery_charging;
            next.battery_saver = guard.state.battery_saver;
            next.network_connected = guard.state.network_connected;
            next.wifi_enabled = guard.state.wifi_enabled;
            next.wifi_label = guard.state.wifi_label.clone();
            next.brightness = guard.state.brightness;
        }
        next
    }

    /// Queues a debounced display brightness update on the background worker.
    pub fn set_brightness(&self, level: u8) {
        let clamped = level.min(100);
        if let Ok(mut guard) = self.shared.lock() {
            guard.brightness_generation = guard.brightness_generation.wrapping_add(1);
            guard.state.brightness = clamped;
        }
        if let Some(tx) = &self.brightness_tx {
            let _ = tx.send(clamped);
        }
    }

    /// Signals background worker threads to stop without blocking shell exit on slow WMI/CLI calls.
    pub fn stop(&mut self) {
        self.stop_flag.store(true, Ordering::Relaxed);
        self.brightness_tx.take();
    }
}

impl Drop for SystemStatusPoller {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Applies a Quick Settings `ShellCommand` to `state`, dispatching Windows 11 actions/URIs
/// and routing brightness updates through `poller` (if provided).
pub fn handle_quick_settings_command(
    state: &mut QuickSettingsState,
    cmd: &ShellCommand,
    poller: Option<&SystemStatusPoller>,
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
            if let Some(p) = poller {
                p.set_brightness(clamped);
            } else {
                apply_display_brightness_cim(clamped);
            }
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
            state.battery_charging = sps.ACLineStatus == 1 || (sps.BatteryFlag & 8) != 0;
            state.battery_percent = if sps.BatteryLifePercent <= 100 {
                Some(sps.BatteryLifePercent)
            } else {
                None
            };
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
                    state.network_connected = true;
                    state.wifi_enabled = true;
                    state.wifi_label = ssid;
                } else if text.to_ascii_lowercase().contains("disconnected") {
                    state.network_connected = false;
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

fn apply_display_brightness_cim(level: u8) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use std::process::Command;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let script = format!(
            "Get-CimInstance -Namespace root/WMI -ClassName WmiMonitorBrightnessMethods -ErrorAction SilentlyContinue | Select-Object -First 1 | Invoke-CimMethod -MethodName WmiSetBrightness -Arguments @{{ Timeout = 1; Brightness = {level} }} | Out-Null"
        );
        let _ = Command::new("powershell")
            .args(["-NoProfile", "-Command", &script])
            .creation_flags(CREATE_NO_WINDOW)
            .output();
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
        assert!(handle_quick_settings_command(
            &mut qs,
            &ShellCommand::ToggleDnd,
            None
        ));
        assert!(qs.dnd_enabled);

        assert!(handle_quick_settings_command(
            &mut qs,
            &ShellCommand::SetBrightness(150),
            None
        ));
        assert_eq!(qs.brightness, 100);

        assert!(handle_quick_settings_command(
            &mut qs,
            &ShellCommand::ToggleAirplaneMode,
            None
        ));
        assert!(qs.airplane_mode);
        assert!(!qs.wifi_enabled);
        assert!(!qs.bluetooth_enabled);

        assert!(!handle_quick_settings_command(
            &mut qs,
            &ShellCommand::Retile,
            None
        ));
    }

    #[test]
    fn brightness_generation_prevents_stale_poll_overwrite() {
        let mut shared = PollerShared {
            state: QuickSettingsState {
                brightness: 90,
                ..QuickSettingsState::default()
            },
            brightness_generation: 2,
        };

        // Simulate a slow poll that started at generation 1 and returned stale brightness 40.
        let stale_poll = QuickSettingsState {
            brightness: 40,
            network_connected: true,
            ..QuickSettingsState::default()
        };
        apply_polled_snapshot(&mut shared, stale_poll, 1);
        assert_eq!(shared.state.brightness, 90);
        assert!(shared.state.network_connected);

        // When generation matches, polled brightness updates normally.
        let fresh_poll = QuickSettingsState {
            brightness: 55,
            ..QuickSettingsState::default()
        };
        apply_polled_snapshot(&mut shared, fresh_poll, 2);
        assert_eq!(shared.state.brightness, 55);
    }
}
