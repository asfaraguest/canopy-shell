use std::fs;
use std::path::{Path, PathBuf};

use crate::state::{AppConfig, ShellMode};

/// Returns the default configuration file path (`%USERPROFILE%\.config\canopy-shell\config.toml` on Windows,
/// or `$XDG_CONFIG_HOME/canopy-shell/config.toml` / `~/.config/canopy-shell/config.toml` on Unix).
pub fn default_config_path() -> PathBuf {
    #[cfg(windows)]
    {
        if let Ok(profile) = std::env::var("USERPROFILE") {
            return PathBuf::from(profile)
                .join(".config")
                .join("canopy-shell")
                .join("config.toml");
        }
        if let Ok(appdata) = std::env::var("APPDATA") {
            return PathBuf::from(appdata)
                .join("canopy-shell")
                .join("config.toml");
        }
    }
    #[cfg(not(windows))]
    {
        if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
            return PathBuf::from(xdg).join("canopy-shell").join("config.toml");
        }
        if let Ok(home) = std::env::var("HOME") {
            return PathBuf::from(home)
                .join(".config")
                .join("canopy-shell")
                .join("config.toml");
        }
    }
    PathBuf::from("canopy-shell.toml")
}

/// Loads configuration from `path`, falling back to `AppConfig::default()` if the file
/// does not exist or cannot be parsed (logging a warning on read/parse errors).
pub fn load_config(path: &Path) -> AppConfig {
    match fs::read_to_string(path) {
        Ok(contents) => match toml::from_str(&contents) {
            Ok(cfg) => cfg,
            Err(err) => {
                eprintln!(
                    "canopy-shell: warning: failed to parse config '{}': {err}; using defaults",
                    path.display()
                );
                AppConfig::default()
            }
        },
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => AppConfig::default(),
        Err(err) => {
            eprintln!(
                "canopy-shell: warning: failed to read config '{}': {err}; using defaults",
                path.display()
            );
            AppConfig::default()
        }
    }
}

/// Saves configuration to `path`, creating parent directories if needed.
pub fn save_config(path: &Path, config: &AppConfig) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    let serialized = toml::to_string_pretty(config)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    fs::write(path, serialized)
}

/// Parses CLI flags (`--mode hybrid` or `--mode shell`) to override the configured `ShellMode`.
pub fn apply_cli_overrides(config: &mut AppConfig, args: &[String]) {
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        if arg == "--mode" {
            match iter.next() {
                Some(val) => match val.to_ascii_lowercase().as_str() {
                    "hybrid" | "hybrid-overlay" | "overlay" => {
                        config.mode = ShellMode::HybridOverlay;
                    }
                    "shell" | "true-shell" | "trueshell" => {
                        config.mode = ShellMode::TrueShell;
                    }
                    other => {
                        eprintln!(
                            "canopy-shell: warning: unrecognized --mode value '{other}' (expected 'hybrid' or 'true-shell')"
                        );
                    }
                },
                None => {
                    eprintln!("canopy-shell: warning: --mode flag requires a value ('hybrid' or 'true-shell')");
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_toml_config() {
        let cfg = AppConfig::default();
        let toml_str = toml::to_string_pretty(&cfg).unwrap();
        let parsed: AppConfig = toml::from_str(&toml_str).unwrap();
        assert_eq!(cfg, parsed);
    }

    #[test]
    fn cli_mode_override() {
        let mut cfg = AppConfig::default();
        assert_eq!(cfg.mode, ShellMode::HybridOverlay);
        apply_cli_overrides(&mut cfg, &["--mode".to_string(), "true-shell".to_string()]);
        assert_eq!(cfg.mode, ShellMode::TrueShell);
        apply_cli_overrides(&mut cfg, &["--mode".to_string(), "hybrid".to_string()]);
        assert_eq!(cfg.mode, ShellMode::HybridOverlay);
    }
}
