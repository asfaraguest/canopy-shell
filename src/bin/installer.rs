use std::env;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use canopy_shell::config::{default_config_path, load_config, save_config};
use canopy_shell::state::ShellMode;

#[derive(Debug, Clone, PartialEq, Eq)]
enum Action {
    Interactive,
    Install(ShellMode),
    Uninstall,
    Help,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct CliOptions {
    action: Action,
    binary_override: Option<PathBuf>,
}

fn parse_args(args: &[String]) -> Result<CliOptions, String> {
    let mut action = Action::Interactive;
    let mut mode: Option<ShellMode> = None;
    let mut binary_override: Option<PathBuf> = None;

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--help" | "-h" => {
                action = Action::Help;
            }
            "--uninstall" => {
                action = Action::Uninstall;
            }
            "--install" => {
                action = Action::Install(mode.unwrap_or(ShellMode::HybridOverlay));
            }
            "--mode" => {
                i += 1;
                let val = args
                    .get(i)
                    .ok_or_else(|| "--mode requires a value (hybrid | trueshell)".to_string())?;
                let parsed = match val.to_ascii_lowercase().as_str() {
                    "hybrid" | "hybrid-overlay" | "overlay" | "1" => ShellMode::HybridOverlay,
                    "trueshell" | "true-shell" | "shell" | "2" => ShellMode::TrueShell,
                    _ => {
                        return Err(format!(
                            "Unknown mode '{val}'. Use 'hybrid' or 'trueshell'."
                        ))
                    }
                };
                mode = Some(parsed);
                if matches!(action, Action::Install(_)) {
                    action = Action::Install(parsed);
                }
            }
            "--binary" => {
                i += 1;
                let val = args
                    .get(i)
                    .ok_or_else(|| "--binary requires a file path".to_string())?;
                binary_override = Some(PathBuf::from(val));
            }
            other => {
                return Err(format!(
                    "Unknown argument '{other}'. Run with --help for usage."
                ));
            }
        }
        i += 1;
    }

    if let (Action::Interactive, Some(m)) = (&action, mode) {
        action = Action::Install(m);
    }

    Ok(CliOptions {
        action,
        binary_override,
    })
}

fn print_usage() {
    println!(
        "Canopy Shell Installer (canopy-shell-installer)\n\
         \n\
         USAGE:\n\
           canopy-shell-installer.exe [OPTIONS]\n\
         \n\
         OPTIONS:\n\
           (no args)                 Interactive installer menu\n\
           --install                 Install Canopy Shell\n\
           --mode <hybrid|trueshell> Select mode (1: Hybrid Overlay, 2: True Shell)\n\
           --uninstall               Uninstall and restore Windows Explorer defaults\n\
           --binary <path>           Explicit path to canopy-shell.exe\n\
           -h, --help                Show this help message"
    );
}

fn install_dir() -> PathBuf {
    #[cfg(windows)]
    if let Ok(local) = env::var("LOCALAPPDATA") {
        return PathBuf::from(local).join("canopy-shell");
    }
    PathBuf::from("canopy-shell-install")
}

fn config_dir() -> PathBuf {
    default_config_path()
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("canopy-shell-config"))
}

fn startup_shortcut_path() -> PathBuf {
    #[cfg(windows)]
    if let Ok(appdata) = env::var("APPDATA") {
        return PathBuf::from(appdata)
            .join("Microsoft")
            .join("Windows")
            .join("Start Menu")
            .join("Programs")
            .join("Startup")
            .join("CanopyShell.lnk");
    }
    PathBuf::from("CanopyShell.lnk")
}

/// Escapes a string for use inside a PowerShell single-quoted literal (`'...'`).
/// PowerShell treats ASCII `'` and Unicode curly single quotes (`\u{2018}`, `\u{2019}`,
/// `\u{201A}`, `\u{201B}`) as single-quote delimiters, so all of them must be doubled.
#[cfg(any(windows, test))]
fn escape_ps_single_quoted(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\'' | '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{201B}' => {
                out.push(ch);
                out.push(ch);
            }
            _ => out.push(ch),
        }
    }
    out
}

fn find_shell_binary(override_path: Option<&Path>) -> Result<PathBuf, String> {
    if let Some(p) = override_path {
        if p.is_file() {
            return Ok(p.to_path_buf());
        }
        return Err(format!("Specified binary not found: {}", p.display()));
    }

    let exe_name = if cfg!(windows) {
        "canopy-shell.exe"
    } else {
        "canopy-shell"
    };

    if let Ok(curr) = env::current_exe() {
        if let Some(dir) = curr.parent() {
            let candidate = dir.join(exe_name);
            if candidate.is_file() {
                return Ok(candidate);
            }
        }
    }

    Err(format!(
        "Could not locate {exe_name} next to the installer executable. Pass --binary <path>."
    ))
}

fn prompt_interactive() -> Result<Action, String> {
    println!();
    println!("==========================================");
    println!("         Canopy Shell Installer           ");
    println!("==========================================");
    println!();
    println!("Choose an option:");
    println!("  [1] Install - Hybrid Overlay Mode (Recommended)");
    println!("      - Keeps explorer.exe running, hides Windows taskbar & desktop icons.");
    println!("      - Adds a Startup shortcut; press Ctrl+Alt+Shift+R anytime to restore.");
    println!();
    println!("  [2] Install - True Shell Replacement Mode (Advanced)");
    println!("      - Sets HKCU\\...\\Winlogon\\Shell to canopy-shell.exe.");
    println!("      - Win+E still launches explorer.exe as File Manager.");
    println!();
    println!("  [3] Uninstall & Restore Windows Explorer");
    println!();
    print!("Enter 1, 2, or 3: ");
    io::stdout().flush().map_err(|e| e.to_string())?;

    let mut input = String::new();
    io::stdin()
        .read_line(&mut input)
        .map_err(|e| e.to_string())?;

    match input.trim() {
        "1" => Ok(Action::Install(ShellMode::HybridOverlay)),
        "2" => Ok(Action::Install(ShellMode::TrueShell)),
        "3" => Ok(Action::Uninstall),
        other => Err(format!("Invalid selection '{other}'.")),
    }
}

fn run_install(mode: ShellMode, binary_override: Option<&Path>) -> Result<(), String> {
    let src_bin = find_shell_binary(binary_override)?;
    let inst_dir = install_dir();
    let cfg_dir = config_dir();
    fs::create_dir_all(&inst_dir).map_err(|e| e.to_string())?;
    fs::create_dir_all(&cfg_dir).map_err(|e| e.to_string())?;

    let exe_name = if cfg!(windows) {
        "canopy-shell.exe"
    } else {
        "canopy-shell"
    };
    let target_exe = inst_dir.join(exe_name);
    fs::copy(&src_bin, &target_exe).map_err(|e| {
        format!(
            "Failed to copy {} to {}: {e}",
            src_bin.display(),
            target_exe.display()
        )
    })?;
    println!("Installed binary to {}", target_exe.display());

    let cfg_path = default_config_path();
    let mut cfg = load_config(&cfg_path);
    cfg.mode = mode;
    save_config(&cfg_path, &cfg).map_err(|e| format!("Failed to save config: {e}"))?;
    println!("Saved {:?} configuration to {}", mode, cfg_path.display());

    #[cfg(windows)]
    win_ops::apply_install_mode(mode, &target_exe, &inst_dir, &cfg_dir)?;

    #[cfg(not(windows))]
    {
        let _ = startup_shortcut_path();
        println!("(Linux dry-run: skipped Windows registry & Startup shortcut updates)");
    }

    println!("Installation complete!");
    Ok(())
}

fn run_uninstall() -> Result<(), String> {
    let inst_dir = install_dir();
    let cfg_dir = config_dir();

    #[cfg(windows)]
    win_ops::uninstall(&inst_dir, &cfg_dir)?;

    #[cfg(not(windows))]
    {
        let _ = (inst_dir, cfg_dir, startup_shortcut_path());
        println!("(Linux dry-run: skipped Windows registry & process cleanup)");
    }

    println!("Canopy Shell uninstalled.");
    Ok(())
}

#[cfg(windows)]
mod win_ops {
    use std::ffi::OsStr;
    use std::fs;
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::process::CommandExt;
    use std::path::Path;
    use std::process::Command;

    use windows::core::{w, PCWSTR};
    use windows::Win32::Foundation::{ERROR_MORE_DATA, ERROR_SUCCESS};
    use windows::Win32::System::Registry::{
        RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW,
        RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_OPTION_NON_VOLATILE,
        REG_SZ,
    };

    use canopy_shell::state::ShellMode;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const WINLOGON_SUBKEY: PCWSTR = w!("Software\\Microsoft\\Windows NT\\CurrentVersion\\Winlogon");

    fn to_wide(s: &str) -> Vec<u16> {
        OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    fn read_winlogon_shell() -> Option<String> {
        unsafe {
            let mut hkey = HKEY::default();
            if RegOpenKeyExW(HKEY_CURRENT_USER, WINLOGON_SUBKEY, 0, KEY_READ, &mut hkey)
                != ERROR_SUCCESS
            {
                return None;
            }
            let mut bytes: u32 = 0;
            let probe = RegQueryValueExW(hkey, w!("Shell"), None, None, None, Some(&mut bytes));
            if (probe != ERROR_SUCCESS && probe != ERROR_MORE_DATA) || bytes == 0 {
                let _ = RegCloseKey(hkey);
                return None;
            }
            let mut buf = vec![0u16; (bytes as usize).div_ceil(2)];
            let status = RegQueryValueExW(
                hkey,
                w!("Shell"),
                None,
                None,
                Some(buf.as_mut_ptr() as *mut u8),
                Some(&mut bytes),
            );
            let _ = RegCloseKey(hkey);
            if status != ERROR_SUCCESS {
                return None;
            }
            let u16_len = (bytes as usize) / 2;
            let trimmed = buf[..u16_len.min(buf.len())]
                .iter()
                .take_while(|&&c| c != 0)
                .copied()
                .collect::<Vec<u16>>();
            Some(String::from_utf16_lossy(&trimmed))
        }
    }

    fn write_winlogon_shell(value: &str) -> Result<(), String> {
        unsafe {
            let mut hkey = HKEY::default();
            let status = RegCreateKeyExW(
                HKEY_CURRENT_USER,
                WINLOGON_SUBKEY,
                0,
                None,
                REG_OPTION_NON_VOLATILE,
                KEY_WRITE,
                None,
                &mut hkey,
                None,
            );
            if status != ERROR_SUCCESS {
                return Err(format!("RegCreateKeyExW failed: {:?}", status));
            }
            let wide = to_wide(value);
            let bytes = std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2);
            let set_status = RegSetValueExW(hkey, w!("Shell"), 0, REG_SZ, Some(bytes));
            let _ = RegCloseKey(hkey);
            if set_status != ERROR_SUCCESS {
                return Err(format!("RegSetValueExW failed: {:?}", set_status));
            }
            Ok(())
        }
    }

    fn delete_winlogon_shell() {
        unsafe {
            let mut hkey = HKEY::default();
            if RegOpenKeyExW(HKEY_CURRENT_USER, WINLOGON_SUBKEY, 0, KEY_WRITE, &mut hkey)
                == ERROR_SUCCESS
            {
                let _ = RegDeleteValueW(hkey, w!("Shell"));
                let _ = RegCloseKey(hkey);
            }
        }
    }

    fn create_startup_shortcut(
        shortcut: &Path,
        target_exe: &Path,
        work_dir: &Path,
    ) -> Result<(), String> {
        if let Some(parent) = shortcut.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let sc_esc = super::escape_ps_single_quoted(&shortcut.display().to_string());
        let exe_esc = super::escape_ps_single_quoted(&target_exe.display().to_string());
        let dir_esc = super::escape_ps_single_quoted(&work_dir.display().to_string());
        let ps = format!(
            "$s=(New-Object -ComObject WScript.Shell).CreateShortcut('{sc_esc}');$s.TargetPath='{exe_esc}';$s.Arguments='--mode hybrid';$s.WorkingDirectory='{dir_esc}';$s.Description='Canopy Shell (Hybrid Overlay)';$s.Save()"
        );
        let status = Command::new("powershell")
            .args(["-NoProfile", "-Command", &ps])
            .creation_flags(CREATE_NO_WINDOW)
            .status()
            .map_err(|e| format!("Failed to create startup shortcut: {e}"))?;
        if !status.success() {
            return Err("PowerShell shortcut creation exited with non-zero status".to_string());
        }
        Ok(())
    }

    fn restore_or_clear_winlogon_shell(backup_file: &Path) -> Result<(), String> {
        if let Ok(prev) = fs::read_to_string(backup_file) {
            let trimmed = prev.trim();
            if !trimmed.is_empty() && !trimmed.to_ascii_lowercase().contains("canopy-shell.exe") {
                write_winlogon_shell(trimmed)?;
                let _ = fs::remove_file(backup_file);
                println!("Restored previous Winlogon\\Shell: {trimmed}");
                return Ok(());
            }
        }
        delete_winlogon_shell();
        let _ = fs::remove_file(backup_file);
        println!("Removed Winlogon\\Shell override (reverted to explorer.exe).");
        Ok(())
    }

    pub fn apply_install_mode(
        mode: ShellMode,
        target_exe: &Path,
        inst_dir: &Path,
        cfg_dir: &Path,
    ) -> Result<(), String> {
        let shortcut = super::startup_shortcut_path();
        let backup_file = cfg_dir.join("winlogon_shell_backup.txt");

        match mode {
            ShellMode::HybridOverlay => {
                if let Some(existing) = read_winlogon_shell() {
                    if existing.to_ascii_lowercase().contains("canopy-shell.exe") {
                        restore_or_clear_winlogon_shell(&backup_file)?;
                    }
                }
                create_startup_shortcut(&shortcut, target_exe, inst_dir)?;
                println!("Created Startup shortcut: {}", shortcut.display());
            }
            ShellMode::TrueShell => {
                if shortcut.exists() {
                    let _ = fs::remove_file(&shortcut);
                }
                if let Some(existing) = read_winlogon_shell() {
                    if !existing.to_ascii_lowercase().contains("canopy-shell.exe") {
                        let _ = fs::write(&backup_file, existing);
                    }
                }
                let shell_cmd = format!("\"{}\" --mode true-shell", target_exe.display());
                write_winlogon_shell(&shell_cmd)?;
                println!("Configured HKCU Winlogon\\Shell -> {shell_cmd}");
                println!("Sign out and sign back in to start Canopy Shell as your primary shell.");
            }
        }
        Ok(())
    }

    pub fn uninstall(inst_dir: &Path, cfg_dir: &Path) -> Result<(), String> {
        let _ = Command::new("taskkill")
            .args(["/IM", "canopy-shell.exe", "/F"])
            .creation_flags(CREATE_NO_WINDOW)
            .status();

        let installed = inst_dir.join("canopy-shell.exe");
        if installed.is_file() {
            let _ = Command::new(installed).arg("--restore").status();
        }

        let shortcut = super::startup_shortcut_path();
        if shortcut.exists() {
            let _ = fs::remove_file(&shortcut);
            println!("Removed Startup shortcut.");
        }

        let backup_file = cfg_dir.join("winlogon_shell_backup.txt");
        if let Some(current) = read_winlogon_shell() {
            if current.to_ascii_lowercase().contains("canopy-shell.exe") {
                restore_or_clear_winlogon_shell(&backup_file)?;
            }
        }

        if inst_dir.exists() && fs::remove_dir_all(inst_dir).is_ok() {
            println!("Removed {}", inst_dir.display());
        }

        let explorer = std::env::var("WINDIR")
            .map(|w| std::path::PathBuf::from(w).join("explorer.exe"))
            .unwrap_or_else(|_| std::path::PathBuf::from("explorer.exe"));
        let _ = Command::new(explorer).spawn();
        Ok(())
    }
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let opts = match parse_args(&args) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("Error: {e}");
            std::process::exit(1);
        }
    };

    let action = match opts.action {
        Action::Interactive => match prompt_interactive() {
            Ok(a) => a,
            Err(e) => {
                eprintln!("Error: {e}");
                std::process::exit(1);
            }
        },
        other => other,
    };

    let res = match action {
        Action::Help => {
            print_usage();
            Ok(())
        }
        Action::Install(mode) => run_install(mode, opts.binary_override.as_deref()),
        Action::Uninstall => run_uninstall(),
        Action::Interactive => unreachable!(),
    };

    if let Err(e) = res {
        eprintln!("Error: {e}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_cli_flags() {
        let opts = parse_args(&[
            "installer.exe".into(),
            "--install".into(),
            "--mode".into(),
            "trueshell".into(),
        ])
        .unwrap();
        assert_eq!(opts.action, Action::Install(ShellMode::TrueShell));

        let opts2 = parse_args(&[
            "installer.exe".into(),
            "--mode".into(),
            "hybrid".into(),
            "--binary".into(),
            "C:\\canopy\\canopy-shell.exe".into(),
        ])
        .unwrap();
        assert_eq!(opts2.action, Action::Install(ShellMode::HybridOverlay));
        assert_eq!(
            opts2.binary_override,
            Some(PathBuf::from("C:\\canopy\\canopy-shell.exe"))
        );

        let opts3 = parse_args(&["installer.exe".into(), "--uninstall".into()]).unwrap();
        assert_eq!(opts3.action, Action::Uninstall);
    }

    #[test]
    fn escapes_powershell_single_quotes() {
        assert_eq!(
            escape_ps_single_quoted("C:\\Users\\O'Connor\\canopy-shell.exe"),
            "C:\\Users\\O''Connor\\canopy-shell.exe"
        );
        assert_eq!(
            escape_ps_single_quoted("C:\\\u{2018}a\u{2019}\u{201A}\u{201B}\\app.exe"),
            "C:\\\u{2018}\u{2018}a\u{2019}\u{2019}\u{201A}\u{201A}\u{201B}\u{201B}\\app.exe"
        );
    }
}
