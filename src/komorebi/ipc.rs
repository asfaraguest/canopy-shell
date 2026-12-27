use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

#[cfg(windows)]
use std::sync::atomic::AtomicIsize;

use crate::komorebi::models::{Notification, State};
use crate::state::KomorebiSnapshot;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Maximum buffered line length (1 MB) before an oversized pipe line is discarded.
const MAX_PIPE_LINE_BYTES: usize = 1024 * 1024;

/// Callback invoked whenever a new `KomorebiSnapshot` is received.
pub type SnapshotCallback = Arc<dyn Fn(&KomorebiSnapshot) + Send + Sync>;

/// Validates that a komorebi pipe name is non-empty and contains only `[A-Za-z0-9_-]`.
pub fn validate_pipe_name(name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err("pipe name must not be empty".to_string());
    }
    if !name
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err(format!(
            "pipe name '{name}' contains invalid characters (allowed: [A-Za-z0-9_-])"
        ));
    }
    Ok(())
}

/// Accumulates raw pipe bytes into newline-delimited UTF-8 lines with a 1 MB line cap.
///
/// Buffering raw bytes until `\n` ensures multi-byte UTF-8 characters split across
/// consecutive `ReadFile` chunks are decoded intact.
#[derive(Debug, Default)]
pub struct PipeLineBuffer {
    buf: Vec<u8>,
    discarding_oversized: bool,
}

impl PipeLineBuffer {
    pub fn new() -> Self {
        Self::default()
    }

    /// Appends a raw byte chunk and returns any complete, valid UTF-8 lines terminated by `\n`.
    pub fn push_chunk(&mut self, chunk: &[u8]) -> Vec<String> {
        let mut lines = Vec::new();
        let mut rest = chunk;

        while !rest.is_empty() {
            if self.discarding_oversized {
                if let Some(nl) = rest.iter().position(|&b| b == b'\n') {
                    self.discarding_oversized = false;
                    self.buf.clear();
                    rest = &rest[nl + 1..];
                } else {
                    break;
                }
                continue;
            }

            if let Some(nl) = rest.iter().position(|&b| b == b'\n') {
                let segment = &rest[..nl];
                if self.buf.len().saturating_add(segment.len()) <= MAX_PIPE_LINE_BYTES {
                    self.buf.extend_from_slice(segment);
                    if let Ok(line) = std::str::from_utf8(&self.buf) {
                        let trimmed = line.trim();
                        if !trimmed.is_empty() {
                            lines.push(trimmed.to_string());
                        }
                    }
                }
                self.buf.clear();
                rest = &rest[nl + 1..];
            } else {
                if self.buf.len().saturating_add(rest.len()) > MAX_PIPE_LINE_BYTES {
                    self.buf.clear();
                    self.discarding_oversized = true;
                } else {
                    self.buf.extend_from_slice(rest);
                }
                break;
            }
        }

        lines
    }
}

/// Manages komorebi IPC: Named Pipe listener, `subscribe-pipe` supervisor, and `komorebic` commands.
pub struct KomorebiClient {
    pipe_name: String,
    snapshot: Arc<Mutex<KomorebiSnapshot>>,
    running: Arc<AtomicBool>,
    #[cfg(windows)]
    stop_event: Arc<AtomicIsize>,
    on_update: Option<SnapshotCallback>,
}

impl KomorebiClient {
    pub fn new(pipe_name: impl Into<String>, on_update: Option<SnapshotCallback>) -> Self {
        Self {
            pipe_name: pipe_name.into(),
            snapshot: Arc::new(Mutex::new(KomorebiSnapshot::default())),
            running: Arc::new(AtomicBool::new(false)),
            #[cfg(windows)]
            stop_event: Arc::new(AtomicIsize::new(0)),
            on_update,
        }
    }

    /// Creates a `KomorebiClient` after validating the pipe name.
    pub fn try_new(
        pipe_name: impl Into<String>,
        on_update: Option<SnapshotCallback>,
    ) -> Result<Self, String> {
        let pipe_name = pipe_name.into();
        validate_pipe_name(&pipe_name)?;
        Ok(Self::new(pipe_name, on_update))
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
        if let Err(err) = validate_pipe_name(&self.pipe_name) {
            eprintln!("[komorebi] refusing to start IPC: {err}");
            return;
        }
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

        // Windows Named Pipe server thread with overlapped I/O + stop event cancellation.
        #[cfg(windows)]
        {
            let pipe_path = self.full_pipe_path();
            let snapshot = Arc::clone(&self.snapshot);
            let running = Arc::clone(&self.running);
            let stop_event = Arc::clone(&self.stop_event);
            let on_update = self.on_update.clone();
            thread::spawn(move || {
                run_named_pipe_server(
                    &pipe_path,
                    &running,
                    &stop_event,
                    &snapshot,
                    on_update.as_ref(),
                );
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

    /// Signals background threads to stop and wakes any blocked named-pipe I/O.
    pub fn stop(&self) {
        self.running.store(false, Ordering::SeqCst);
        #[cfg(windows)]
        {
            let raw = self.stop_event.load(Ordering::SeqCst);
            if raw != 0 {
                use windows::Win32::Foundation::HANDLE;
                use windows::Win32::System::Threading::SetEvent;
                unsafe {
                    let _ = SetEvent(HANDLE(raw as *mut _));
                }
            }
        }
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
    stop_event_slot: &Arc<AtomicIsize>,
    snapshot: &Arc<Mutex<KomorebiSnapshot>>,
    on_update: Option<&SnapshotCallback>,
) {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{
        CloseHandle, ERROR_IO_PENDING, ERROR_PIPE_CONNECTED, HANDLE, WAIT_OBJECT_0,
    };
    use windows::Win32::Storage::FileSystem::{
        ReadFile, FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, PIPE_ACCESS_INBOUND,
    };
    use windows::Win32::System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE,
        PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
    };
    use windows::Win32::System::Threading::{
        CreateEventW, ResetEvent, WaitForMultipleObjects, INFINITE,
    };
    use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};

    let Ok(stop_event) = (unsafe { CreateEventW(None, true, false, None) }) else {
        return;
    };
    let Ok(io_event) = (unsafe { CreateEventW(None, true, false, None) }) else {
        unsafe {
            let _ = CloseHandle(stop_event);
        }
        return;
    };

    stop_event_slot.store(stop_event.0 as isize, Ordering::SeqCst);
    if !running.load(Ordering::SeqCst) {
        stop_event_slot.store(0, Ordering::SeqCst);
        unsafe {
            let _ = CloseHandle(io_event);
            let _ = CloseHandle(stop_event);
        }
        return;
    }

    let wide_name: Vec<u16> = pipe_path.encode_utf16().chain(std::iter::once(0)).collect();

    while running.load(Ordering::SeqCst) {
        let handle: HANDLE = unsafe {
            CreateNamedPipeW(
                PCWSTR(wide_name.as_ptr()),
                PIPE_ACCESS_INBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE | FILE_FLAG_OVERLAPPED,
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

        let mut connect_ov = OVERLAPPED {
            hEvent: io_event,
            ..Default::default()
        };
        unsafe {
            let _ = ResetEvent(io_event);
        }

        let connected = match unsafe { ConnectNamedPipe(handle, Some(&mut connect_ov)) } {
            Ok(()) => true,
            Err(err) if err.code() == ERROR_PIPE_CONNECTED.into() => true,
            Err(err) if err.code() == ERROR_IO_PENDING.into() => {
                let handles = [stop_event, io_event];
                let wait = unsafe { WaitForMultipleObjects(&handles, false, INFINITE) };
                if wait == WAIT_OBJECT_0 {
                    unsafe {
                        let _ = CancelIoEx(handle, Some(&connect_ov));
                    }
                    false
                } else {
                    let mut transferred: u32 = 0;
                    unsafe { GetOverlappedResult(handle, &connect_ov, &mut transferred, false) }
                        .is_ok()
                }
            }
            Err(_) => false,
        };

        if connected && running.load(Ordering::SeqCst) {
            let mut line_buf = PipeLineBuffer::new();
            let mut buf = [0u8; 8192];

            loop {
                if !running.load(Ordering::SeqCst) {
                    break;
                }

                let mut read_ov = OVERLAPPED {
                    hEvent: io_event,
                    ..Default::default()
                };
                unsafe {
                    let _ = ResetEvent(io_event);
                }

                let mut bytes_read: u32 = 0;
                let read_ok = match unsafe {
                    ReadFile(handle, Some(&mut buf), None, Some(&mut read_ov))
                } {
                    Ok(()) => unsafe {
                        GetOverlappedResult(handle, &read_ov, &mut bytes_read, false).is_ok()
                    },
                    Err(err) if err.code() == ERROR_IO_PENDING.into() => {
                        let handles = [stop_event, io_event];
                        let wait = unsafe { WaitForMultipleObjects(&handles, false, INFINITE) };
                        if wait == WAIT_OBJECT_0 {
                            unsafe {
                                let _ = CancelIoEx(handle, Some(&read_ov));
                            }
                            false
                        } else {
                            unsafe { GetOverlappedResult(handle, &read_ov, &mut bytes_read, false) }
                                .is_ok()
                        }
                    }
                    Err(_) => false,
                };

                if !read_ok || bytes_read == 0 {
                    break;
                }

                for line in line_buf.push_chunk(&buf[..bytes_read as usize]) {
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

    stop_event_slot.store(0, Ordering::SeqCst);
    unsafe {
        let _ = CloseHandle(io_event);
        let _ = CloseHandle(stop_event);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pipe_name_validation_accepts_safe_names_and_rejects_invalid() {
        assert!(validate_pipe_name("canopy_komorebi_pipe").is_ok());
        assert!(validate_pipe_name("pipe-123_ABC").is_ok());

        assert!(validate_pipe_name("").is_err());
        assert!(validate_pipe_name("bad/pipe").is_err());
        assert!(validate_pipe_name(r"bad\pipe").is_err());
        assert!(validate_pipe_name("pipe with spaces").is_err());
        assert!(validate_pipe_name("../traversal").is_err());
        assert!(validate_pipe_name("pipe.name").is_err());
        assert!(KomorebiClient::try_new("bad/pipe", None).is_err());
    }

    #[test]
    fn full_pipe_path_matches_windows_format() {
        let client = KomorebiClient::new("canopy_komorebi_pipe", None);
        assert_eq!(client.full_pipe_path(), r"\\.\pipe\canopy_komorebi_pipe");
    }

    #[test]
    fn pipe_line_buffer_preserves_multibyte_utf8_across_split_chunks() {
        let mut buffer = PipeLineBuffer::new();
        let payload = "日本語テスト 🚀 Terminal\nnext_line\n".as_bytes();
        // Split right inside the 3-byte Japanese char and 4-byte emoji.
        let split_a = 4;
        let split_b = 18;

        assert!(buffer.push_chunk(&payload[..split_a]).is_empty());
        assert!(buffer.push_chunk(&payload[split_a..split_b]).is_empty());

        let lines = buffer.push_chunk(&payload[split_b..]);
        assert_eq!(lines, vec!["日本語テスト 🚀 Terminal", "next_line"]);
    }

    #[test]
    fn pipe_line_buffer_drops_oversized_lines_and_recovers() {
        let mut buffer = PipeLineBuffer::new();
        let oversized = vec![b'a'; MAX_PIPE_LINE_BYTES + 64];
        assert!(buffer.push_chunk(&oversized).is_empty());
        assert!(buffer.push_chunk(b"more_garbage\nvalid_after\n") == vec!["valid_after"]);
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

        let snap = client
            .apply_pipe_line(line)
            .expect("should parse notification");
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
