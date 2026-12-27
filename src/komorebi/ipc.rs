use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use crate::komorebi::models::{Notification, State};
use crate::state::KomorebiSnapshot;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Callback invoked whenever a new `KomorebiSnapshot` is received.
pub type SnapshotCallback = Arc<dyn Fn(&KomorebiSnapshot) + Send + Sync>;

/// Manages komorebi IPC: Named Pipe listener, `subscribe-pipe` supervisor, and `komorebic` commands.
pub struct KomorebiClient {
    pipe_name: String,
    snapshot: Arc<Mutex<KomorebiSnapshot>>,
    running: Arc<AtomicBool>,
    on_update: Option<SnapshotCallback>,
}

impl KomorebiClient {
    pub fn new(pipe_name: impl Into<String>, on_update: Option<SnapshotCallback>) -> Self {
        Self {
            pipe_name: pipe_name.into(),
            snapshot: Arc::new(Mutex::new(KomorebiSnapshot::default())),
            running: Arc::new(AtomicBool::new(false)),
            on_update,
        }
    }

    /// Returns the full Windows named pipe path (`\\.\pipe\<name>`).
    pub fn full_pipe_path(&self) -> String {
        format!(r"\\.\pipe\{}", self.pipe_name)
    }

    /// Returns a clone of the latest `KomorebiSnapshot`.
    pub fn snapshot(&self) -> KomorebiSnapshot {
        self.snapshot
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_default()
    }

    /// Starts the Named Pipe server, fetches initial state, and spawns the `subscribe-pipe` loop.
    pub fn start(&self) {
        if self.running.swap(true, Ordering::SeqCst) {
            return;
        }

        // Initial state fetch in background so startup never blocks.
        let snapshot_init = Arc::clone(&self.snapshot);
        let on_update_init = self.on_update.clone();
        thread::spawn(move || {
            if let Ok(snap) = Self::fetch_state() {
                update_snapshot(&snapshot_init, on_update_init.as_ref(), snap);
            }
        });

        // Windows Named Pipe server thread.
        #[cfg(windows)]
        {
            let pipe_path = self.full_pipe_path();
            let snapshot = Arc::clone(&self.snapshot);
            let running = Arc::clone(&self.running);
            let on_update = self.on_update.clone();
            thread::spawn(move || {
                run_named_pipe_server(&pipe_path, &running, &snapshot, on_update.as_ref());
            });
        }

        // Background `komorebic subscribe-pipe` supervisor with retry/reconnect.
        let pipe_name = self.pipe_name.clone();
        let running = Arc::clone(&self.running);
        let snapshot = Arc::clone(&self.snapshot);
        let on_update = self.on_update.clone();
        thread::spawn(move || {
            while running.load(Ordering::SeqCst) {
                // Give the pipe server a brief moment to bind before subscribing.
                sleep_interruptible(&running, Duration::from_millis(250));
                if !running.load(Ordering::SeqCst) {
                    break;
                }

                // Refresh state whenever we (re)connect.
                if let Ok(snap) = Self::fetch_state() {
                    update_snapshot(&snapshot, on_update.as_ref(), snap);
                }

                let mut cmd = komorebic_command(&["subscribe-pipe", &pipe_name]);
                match cmd.status() {
                    Ok(_) => {}
                    Err(_) => {
                        // komorebic not found or komorebi not running yet; mark disconnected and retry.
                        if let Ok(mut guard) = snapshot.lock() {
                            guard.connected = false;
                        }
                    }
                }

                sleep_interruptible(&running, Duration::from_secs(2));
            }
        });
    }

    /// Signals background threads to stop.
    pub fn stop(&self) {
        self.running.store(false, Ordering::SeqCst);
    }

    /// Parses a single JSON line from the komorebi pipe (`Notification` or raw `State`) and updates the snapshot.
    pub fn apply_pipe_line(&self, line: &str) -> Result<KomorebiSnapshot, String> {
        let snap = parse_pipe_line(line)?;
        update_snapshot(&self.snapshot, self.on_update.as_ref(), snap.clone());
        Ok(snap)
    }

    /// Fetches the current komorebi state via `komorebic state`.
    pub fn fetch_state() -> Result<KomorebiSnapshot, String> {
        let output = komorebic_command(&["state"])
            .output()
            .map_err(|e| format!("failed to run komorebic state: {e}"))?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(format!("komorebic state failed: {}", stderr.trim()));
        }

        let stdout = String::from_utf8_lossy(&output.stdout);
        let state: State = serde_json::from_str(&stdout)
            .map_err(|e| format!("failed to parse komorebic state JSON: {e}"))?;
        Ok(state.to_snapshot())
    }

    /// Focuses workspace by 0-based index (`komorebic focus-workspace <idx>`).
    pub fn focus_workspace(&self, index: usize) -> Result<(), String> {
        let idx_str = index.to_string();
        run_komorebic(&["focus-workspace", &idx_str])
    }

    /// Cycles to the next layout (`komorebic cycle-layout next`).
    pub fn cycle_layout(&self) -> Result<(), String> {
        run_komorebic(&["cycle-layout", "next"])
    }

    /// Toggles floating state for the focused window (`komorebic toggle-float`).
    pub fn toggle_float(&self) -> Result<(), String> {
        run_komorebic(&["toggle-float"])
    }

    /// Retiles all managed windows (`komorebic retile`).
    pub fn retile(&self) -> Result<(), String> {
        run_komorebic(&["retile"])
    }

    /// Pauses or resumes komorebi tiling (`komorebic toggle-pause`).
    pub fn toggle_pause(&self) -> Result<(), String> {
        run_komorebic(&["toggle-pause"])
    }
}

/// Parses a newline-delimited JSON payload from komorebi's pipe into a `KomorebiSnapshot`.
pub fn parse_pipe_line(line: &str) -> Result<KomorebiSnapshot, String> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return Err("empty komorebi pipe line".to_string());
    }

    if let Ok(notification) = serde_json::from_str::<Notification>(trimmed) {
        return Ok(notification.state.to_snapshot());
    }

    let state: State = serde_json::from_str(trimmed)
        .map_err(|e| format!("failed to parse komorebi pipe payload: {e}"))?;
    Ok(state.to_snapshot())
}

fn update_snapshot(
    target: &Arc<Mutex<KomorebiSnapshot>>,
    on_update: Option<&SnapshotCallback>,
    snap: KomorebiSnapshot,
) {
    if let Ok(mut guard) = target.lock() {
        *guard = snap.clone();
    }
    if let Some(cb) = on_update {
        cb(&snap);
    }
}

fn komorebic_command(args: &[&str]) -> Command {
    let mut cmd = Command::new("komorebic");
    cmd.args(args);
    #[cfg(windows)]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

fn run_komorebic(args: &[&str]) -> Result<(), String> {
    let output = komorebic_command(args)
        .output()
        .map_err(|e| format!("failed to spawn komorebic {:?}: {e}", args))?;

    if output.status.success() {
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        Err(format!(
            "komorebic {:?} exited with {}: {}",
            args,
            output.status,
            stderr.trim()
        ))
    }
}

fn sleep_interruptible(running: &AtomicBool, total: Duration) {
    let step = Duration::from_millis(100);
    let mut elapsed = Duration::ZERO;
    while elapsed < total && running.load(Ordering::SeqCst) {
        let chunk = (total - elapsed).min(step);
        thread::sleep(chunk);
        elapsed += chunk;
    }
}

#[cfg(windows)]
fn run_named_pipe_server(
    pipe_path: &str,
    running: &AtomicBool,
    snapshot: &Arc<Mutex<KomorebiSnapshot>>,
    on_update: Option<&SnapshotCallback>,
) {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{CloseHandle, ERROR_PIPE_CONNECTED, HANDLE};
    use windows::Win32::Storage::FileSystem::{ReadFile, PIPE_ACCESS_INBOUND};
    use windows::Win32::System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE, PIPE_TYPE_BYTE,
        PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
    };

    let wide_name: Vec<u16> = pipe_path.encode_utf16().chain(std::iter::once(0)).collect();

    while running.load(Ordering::SeqCst) {
        let handle: HANDLE = unsafe {
            CreateNamedPipeW(
                PCWSTR(wide_name.as_ptr()),
                PIPE_ACCESS_INBOUND,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                PIPE_UNLIMITED_INSTANCES,
                0,
                65536,
                0,
                None,
            )
        };

        if handle.is_invalid() {
            sleep_interruptible(running, Duration::from_secs(1));
            continue;
        }

        let connected = match unsafe { ConnectNamedPipe(handle, None) } {
            Ok(()) => true,
            Err(err) => err.code() == ERROR_PIPE_CONNECTED.into(),
        };

        if connected && running.load(Ordering::SeqCst) {
            let mut pending = String::new();
            let mut buf = [0u8; 8192];

            loop {
                if !running.load(Ordering::SeqCst) {
                    break;
                }
                let mut bytes_read: u32 = 0;
                let read_res =
                    unsafe { ReadFile(handle, Some(&mut buf), Some(&mut bytes_read), None) };

                if read_res.is_err() || bytes_read == 0 {
                    break;
                }

                let chunk = String::from_utf8_lossy(&buf[..bytes_read as usize]);
                pending.push_str(&chunk);

                while let Some(newline_pos) = pending.find('\n') {
                    let line: String = pending.drain(..=newline_pos).collect();
                    if let Ok(snap) = parse_pipe_line(&line) {
                        update_snapshot(snapshot, on_update, snap);
                    }
                }
            }
        }

        unsafe {
            let _ = DisconnectNamedPipe(handle);
            let _ = CloseHandle(handle);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_pipe_path_matches_windows_format() {
        let client = KomorebiClient::new("canopy_komorebi_pipe", None);
        assert_eq!(client.full_pipe_path(), r"\\.\pipe\canopy_komorebi_pipe");
    }

    #[test]
    fn apply_pipe_line_updates_snapshot_and_triggers_callback() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let seen_cb = Arc::clone(&seen);
        let cb: SnapshotCallback = Arc::new(move |snap| {
            seen_cb.lock().unwrap().push(snap.clone());
        });

        let client = KomorebiClient::new("canopy_komorebi_pipe", Some(cb));
        let line = r#"{"event":{"type":"FocusWorkspaceNumber","content":0},"state":{"monitors":{"elements":[{"name":"DISPLAY1","workspaces":{"elements":[{"name":"Main","layout":{"Default":"BSP"},"containers":{"elements":[],"focused":0},"floating_windows":[]}],"focused":0}}],"focused":0},"is_paused":false}}"#;

        let snap = client.apply_pipe_line(line).expect("should parse notification");
        assert!(snap.connected);
        assert_eq!(snap.active_workspace().unwrap().name, "Main");
        assert_eq!(client.snapshot(), snap);
        assert_eq!(seen.lock().unwrap().len(), 1);
    }

    #[test]
    fn parse_pipe_line_rejects_empty_and_invalid_json() {
        assert!(parse_pipe_line("   ").is_err());
        assert!(parse_pipe_line("{not json}").is_err());
    }
}
