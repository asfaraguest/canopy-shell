use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::state::{RectI, ShellCommand};
use crate::ui::renderer::{hit_test, HitRegion, RectF};
#[cfg(windows)]
use crate::ui::renderer::{TextAlign, TextStyle};
#[cfg(windows)]
use crate::ui::theme::CanopyTheme;

/// An application entry discovered from Windows Start Menu shortcuts or defaults.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppEntry {
    pub name: String,
    pub path: String,
    pub category: String,
}

/// Returns the standard Windows Start Menu Programs directories from environment variables.
pub fn default_start_menu_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(program_data) = std::env::var("ProgramData") {
        dirs.push(
            PathBuf::from(program_data)
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs"),
        );
    }
    if let Ok(app_data) = std::env::var("APPDATA") {
        dirs.push(
            PathBuf::from(app_data)
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs"),
        );
    }
    dirs
}

const MAX_SCAN_DEPTH: usize = 6;

/// Recursively scans `dirs` for `.lnk` (and `.exe` / `.url`) shortcuts.
pub fn scan_shortcuts_in_dirs(dirs: &[&Path]) -> Vec<AppEntry> {
    let mut entries = Vec::new();
    let mut seen = HashSet::new();

    for dir in dirs {
        if let Ok(meta) = std::fs::symlink_metadata(dir) {
            if !meta.file_type().is_symlink() && meta.is_dir() {
                walk_dir(dir, dir, 0, &mut entries, &mut seen);
            }
        }
    }

    entries.sort_by(|a, b| {
        a.name
            .to_ascii_lowercase()
            .cmp(&b.name.to_ascii_lowercase())
    });
    entries
}

fn walk_dir(
    root: &Path,
    dir: &Path,
    depth: usize,
    out: &mut Vec<AppEntry>,
    seen: &mut HashSet<(String, String)>,
) {
    if depth > MAX_SCAN_DEPTH {
        return;
    }

    let Ok(read_dir) = std::fs::read_dir(dir) else {
        return;
    };

    for entry in read_dir.flatten() {
        let path = entry.path();
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            walk_dir(root, &path, depth + 1, out, seen);
            continue;
        }
        let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
            continue;
        };
        if !ext.eq_ignore_ascii_case("lnk")
            && !ext.eq_ignore_ascii_case("url")
            && !ext.eq_ignore_ascii_case("exe")
        {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let name = stem.trim().to_string();
        if name.is_empty() {
            continue;
        }
        let canonical = path
            .canonicalize()
            .unwrap_or_else(|_| path.clone())
            .to_string_lossy()
            .to_ascii_lowercase();
        let key = (name.to_ascii_lowercase(), canonical);
        if !seen.insert(key) {
            continue;
        }

        let category = path
            .parent()
            .and_then(|p| p.strip_prefix(root).ok())
            .and_then(|rel| rel.iter().next())
            .and_then(|os| os.to_str())
            .unwrap_or("Programs")
            .to_string();

        out.push(AppEntry {
            name,
            path: path.to_string_lossy().into_owned(),
            category,
        });
    }
}

/// Filters `entries` by `query` (case-insensitive), ranking prefix matches before substring matches.
pub fn filter_entries<'a>(entries: &'a [AppEntry], query: &str) -> Vec<&'a AppEntry> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return entries.iter().collect();
    }

    let mut prefix = Vec::new();
    let mut contains = Vec::new();

    for entry in entries {
        let lower = entry.name.to_ascii_lowercase();
        if lower.starts_with(&q) {
            prefix.push(entry);
        } else if lower.contains(&q) || entry.category.to_ascii_lowercase().contains(&q) {
            contains.push(entry);
        }
    }

    prefix.extend(contains);
    prefix
}

#[derive(Debug, Clone)]
pub struct AppMenuItemLayout {
    pub entry: AppEntry,
    pub rect: RectF,
    pub selected: bool,
}

#[derive(Debug, Clone)]
pub struct AppMenuLayout {
    pub bounds: RectF,
    pub search_rect: RectF,
    pub query: String,
    pub items: Vec<AppMenuItemLayout>,
    pub footer_rect: RectF,
    pub hit_regions: Vec<HitRegion<ShellCommand>>,
}

/// Canopy Menu popup launcher state.
#[derive(Debug, Clone)]
pub struct AppMenu {
    pub entries: Vec<AppEntry>,
    pub query: String,
    pub selected_index: usize,
    pub scroll_offset: usize,
    visible_rows: std::cell::Cell<usize>,
    pub hovered_point: Option<(f32, f32)>,
}

impl Default for AppMenu {
    fn default() -> Self {
        Self::new()
    }
}

impl AppMenu {
    pub fn new() -> Self {
        let dirs = default_start_menu_dirs();
        let refs: Vec<&Path> = dirs.iter().map(|p| p.as_path()).collect();
        let mut entries = scan_shortcuts_in_dirs(&refs);

        if entries.is_empty() {
            entries = vec![
                AppEntry {
                    name: "Files".to_string(),
                    path: "explorer.exe".to_string(),
                    category: "System".to_string(),
                },
                AppEntry {
                    name: "Windows Terminal".to_string(),
                    path: "wt.exe".to_string(),
                    category: "System".to_string(),
                },
                AppEntry {
                    name: "Microsoft Edge".to_string(),
                    path: "msedge.exe".to_string(),
                    category: "Internet".to_string(),
                },
                AppEntry {
                    name: "Windows Settings".to_string(),
                    path: "ms-settings:".to_string(),
                    category: "System".to_string(),
                },
            ];
        }

        Self {
            entries,
            query: String::new(),
            selected_index: 0,
            scroll_offset: 0,
            visible_rows: std::cell::Cell::new(12),
            hovered_point: None,
        }
    }

    pub fn rescan(&mut self) {
        let dirs = default_start_menu_dirs();
        let refs: Vec<&Path> = dirs.iter().map(|p| p.as_path()).collect();
        let scanned = scan_shortcuts_in_dirs(&refs);
        if !scanned.is_empty() {
            self.entries = scanned;
            self.selected_index = 0;
            self.scroll_offset = 0;
        }
    }

    pub fn clear_query(&mut self) {
        self.query.clear();
        self.selected_index = 0;
        self.scroll_offset = 0;
    }

    pub fn push_char(&mut self, ch: char) {
        if !ch.is_control() {
            self.query.push(ch);
            self.selected_index = 0;
            self.scroll_offset = 0;
        }
    }

    pub fn pop_char(&mut self) {
        self.query.pop();
        self.selected_index = 0;
        self.scroll_offset = 0;
    }

    pub fn move_selection(&mut self, delta: isize) {
        let count = filter_entries(&self.entries, &self.query).len();
        if count == 0 {
            self.selected_index = 0;
            self.scroll_offset = 0;
            return;
        }
        let cur = self.selected_index.min(count - 1) as isize;
        let next = (cur + delta).clamp(0, count as isize - 1) as usize;
        self.selected_index = next;

        let max_rows = self.visible_rows.get().max(1);
        if self.selected_index < self.scroll_offset {
            self.scroll_offset = self.selected_index;
        } else if self.selected_index >= self.scroll_offset + max_rows {
            self.scroll_offset = self.selected_index + 1 - max_rows;
        }
    }

    pub fn activate_selected(&self) -> Option<ShellCommand> {
        let filtered = filter_entries(&self.entries, &self.query);
        let entry = filtered
            .get(self.selected_index)
            .or_else(|| filtered.first())?;
        Some(command_for_entry(entry))
    }

    pub fn on_mouse_move(&mut self, x: f32, y: f32) {
        self.hovered_point = Some((x, y));
    }

    pub fn on_click(&self, layout: &AppMenuLayout, x: f32, y: f32) -> Option<ShellCommand> {
        hit_test(&layout.hit_regions, x, y)
    }

    pub fn compute_layout(&self, menu_rect: RectI) -> AppMenuLayout {
        let w = menu_rect.width().max(260) as f32;
        let h = menu_rect.height().max(260) as f32;
        let bounds = RectF::new(0.0, 0.0, w, h);
        let pad = 12.0;

        let search_rect = RectF::new(pad, pad, w - pad, pad + 34.0);
        let list_top = search_rect.bottom + 10.0;
        let footer_h = 34.0;
        let list_bottom = (h - pad - footer_h - 6.0).max(list_top);
        let row_h = 34.0;
        let max_rows = ((list_bottom - list_top) / row_h).floor().max(1.0) as usize;
        self.visible_rows.set(max_rows);

        let filtered = filter_entries(&self.entries, &self.query);
        let clamped_sel = if filtered.is_empty() {
            0
        } else {
            self.selected_index.min(filtered.len() - 1)
        };
        let max_scroll = filtered.len().saturating_sub(max_rows);
        let scroll = self.scroll_offset.min(max_scroll);

        let mut items = Vec::new();
        let mut hit_regions = Vec::new();

        for (i, entry) in filtered.into_iter().skip(scroll).take(max_rows).enumerate() {
            let y0 = list_top + i as f32 * row_h;
            let rect = RectF::new(pad, y0, w - pad, y0 + row_h - 3.0);
            hit_regions.push(HitRegion::new(rect, command_for_entry(entry)));
            items.push(AppMenuItemLayout {
                entry: entry.clone(),
                rect,
                selected: scroll + i == clamped_sel,
            });
        }

        let footer_rect = RectF::new(pad, h - pad - footer_h, w - pad, h - pad);

        AppMenuLayout {
            bounds,
            search_rect,
            query: self.query.clone(),
            items,
            footer_rect,
            hit_regions,
        }
    }

    #[cfg(windows)]
    pub fn render(
        &self,
        renderer: &crate::ui::renderer::D2DRenderer,
        layout: &AppMenuLayout,
        theme: &CanopyTheme,
    ) {
        let p = &theme.palette;
        let is_hovered = |r: RectF| -> bool {
            self.hovered_point
                .map(|(hx, hy)| r.contains(hx, hy))
                .unwrap_or(false)
        };

        renderer.fill_rounded_rect(layout.bounds, theme.metrics.corner_radius, p.surface_dark);
        renderer.stroke_rounded_rect(layout.bounds, theme.metrics.corner_radius, p.border, 1.0);

        // Search box
        renderer.fill_rounded_rect(layout.search_rect, theme.metrics.pill_radius, p.card_bg);
        renderer.stroke_rounded_rect(layout.search_rect, theme.metrics.pill_radius, p.accent, 1.0);
        let search_text = if layout.query.is_empty() {
            "Type to search applications..."
        } else {
            layout.query.as_str()
        };
        let search_col = if layout.query.is_empty() {
            p.text_muted
        } else {
            p.text_primary
        };
        renderer.draw_text(
            search_text,
            layout.search_rect.inset(10.0, 0.0),
            search_col,
            TextStyle::Body,
            TextAlign::Left,
        );

        // Application rows or empty state
        if layout.items.is_empty() {
            let empty_rect = RectF::new(
                layout.search_rect.left,
                layout.search_rect.bottom + 24.0,
                layout.search_rect.right,
                layout.search_rect.bottom + 60.0,
            );
            renderer.draw_text(
                "No matching applications",
                empty_rect,
                p.text_muted,
                TextStyle::Body,
                TextAlign::Center,
            );
        }
        for item in &layout.items {
            let hovered = is_hovered(item.rect);
            let bg = if item.selected {
                p.accent.with_alpha(0.35)
            } else if hovered {
                p.pill_hover
            } else {
                p.surface_dark.with_alpha(0.0)
            };
            if item.selected || hovered {
                renderer.fill_rounded_rect(item.rect, theme.metrics.pill_radius, bg);
            }
            if item.selected {
                renderer.stroke_rounded_rect(item.rect, theme.metrics.pill_radius, p.accent, 1.0);
            }

            let name_r = RectF::new(
                item.rect.left + 10.0,
                item.rect.top,
                item.rect.right - 96.0,
                item.rect.bottom,
            );
            let cat_r = RectF::new(
                item.rect.right - 92.0,
                item.rect.top,
                item.rect.right - 10.0,
                item.rect.bottom,
            );
            renderer.draw_text(
                &item.entry.name,
                name_r,
                p.text_primary,
                TextStyle::BodyBold,
                TextAlign::Left,
            );
            renderer.draw_text(
                &item.entry.category,
                cat_r,
                p.text_muted,
                TextStyle::Small,
                TextAlign::Right,
            );
        }

        // Footer hint
        renderer.draw_text(
            "Enter: Launch · Esc: Close",
            layout.footer_rect,
            p.text_muted,
            TextStyle::Small,
            TextAlign::Left,
        );
    }
}

fn command_for_entry(entry: &AppEntry) -> ShellCommand {
    if entry.path.eq_ignore_ascii_case("ms-settings:") {
        ShellCommand::OpenWindowsSettings
    } else {
        ShellCommand::LaunchApp {
            exec: entry.path.clone(),
            args: Vec::new(),
        }
    }
}

/// Launches a `.lnk`, `.exe`, `.url`, or URI via Windows `ShellExecuteW`.
#[cfg(windows)]
pub fn launch_with_shell_execute(target: &str, args: &str) -> Result<(), String> {
    use windows::core::{w, PCWSTR};
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let mut target_w: Vec<u16> = target.encode_utf16().chain(std::iter::once(0)).collect();
    let mut args_w: Vec<u16> = args.encode_utf16().chain(std::iter::once(0)).collect();

    let hinst = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(target_w.as_mut_ptr()),
            if args.is_empty() {
                PCWSTR::null()
            } else {
                PCWSTR(args_w.as_mut_ptr())
            },
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };

    if (hinst.0 as isize) <= 32 {
        Err(format!(
            "ShellExecuteW failed for '{}' (code {})",
            target, hinst.0 as isize
        ))
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scan_shortcuts_and_filter() {
        let tmp = std::env::temp_dir().join(format!("canopy_menu_test_{}", std::process::id()));
        let sub = tmp.join("Accessories");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(tmp.join("Firefox.lnk"), b"lnk").unwrap();
        std::fs::write(sub.join("Notepad.lnk"), b"lnk").unwrap();
        std::fs::write(sub.join("ignore.txt"), b"txt").unwrap();

        let scanned = scan_shortcuts_in_dirs(&[tmp.as_path()]);
        assert_eq!(scanned.len(), 2);
        assert_eq!(scanned[0].name, "Firefox");
        assert_eq!(scanned[1].name, "Notepad");
        assert_eq!(scanned[1].category, "Accessories");

        let filtered = filter_entries(&scanned, "note");
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].name, "Notepad");

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn menu_keyboard_and_click_selection() {
        let mut menu = AppMenu {
            entries: vec![
                AppEntry {
                    name: "Files".to_string(),
                    path: "explorer.exe".to_string(),
                    category: "System".to_string(),
                },
                AppEntry {
                    name: "Terminal".to_string(),
                    path: "wt.exe".to_string(),
                    category: "System".to_string(),
                },
            ],
            query: String::new(),
            selected_index: 0,
            scroll_offset: 0,
            visible_rows: std::cell::Cell::new(12),
            hovered_point: None,
        };

        menu.move_selection(1);
        assert_eq!(
            menu.activate_selected(),
            Some(ShellCommand::LaunchApp {
                exec: "wt.exe".to_string(),
                args: vec![]
            })
        );

        menu.push_char('f');
        assert_eq!(
            menu.activate_selected(),
            Some(ShellCommand::LaunchApp {
                exec: "explorer.exe".to_string(),
                args: vec![]
            })
        );

        let layout = menu.compute_layout(RectI::new(8, 40, 428, 560));
        assert_eq!(layout.items.len(), 1);
        let cmd = menu.on_click(
            &layout,
            layout.items[0].rect.center_x(),
            layout.items[0].rect.center_y(),
        );
        assert_eq!(
            cmd,
            Some(ShellCommand::LaunchApp {
                exec: "explorer.exe".to_string(),
                args: vec![]
            })
        );
    }

    #[test]
    fn walk_dir_respects_max_depth() {
        let tmp = std::env::temp_dir().join(format!("canopy_depth_test_{}", std::process::id()));
        let mut deep = tmp.clone();
        for i in 1..=8 {
            deep = deep.join(format!("d{}", i));
        }
        std::fs::create_dir_all(&deep).unwrap();
        std::fs::write(tmp.join("Shallow.lnk"), b"lnk").unwrap();
        std::fs::write(deep.join("TooDeep.lnk"), b"lnk").unwrap();

        let scanned = scan_shortcuts_in_dirs(&[tmp.as_path()]);
        assert_eq!(scanned.len(), 1);
        assert_eq!(scanned[0].name, "Shallow");

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn app_menu_scroll_offset_tracks_selection() {
        let entries: Vec<AppEntry> = (0..20)
            .map(|i| AppEntry {
                name: format!("App {:02}", i),
                path: format!("app{}.exe", i),
                category: "System".to_string(),
            })
            .collect();
        let mut menu = AppMenu {
            entries,
            query: String::new(),
            selected_index: 0,
            scroll_offset: 0,
            visible_rows: std::cell::Cell::new(5),
            hovered_point: None,
        };

        // Compact height -> only ~5 visible rows
        let layout = menu.compute_layout(RectI::new(8, 40, 428, 300));
        let visible = layout.items.len();
        assert!((1..20).contains(&visible));

        for _ in 0..visible {
            menu.move_selection(1);
        }
        assert_eq!(menu.selected_index, visible);
        assert_eq!(menu.scroll_offset, 1);

        let scrolled_layout = menu.compute_layout(RectI::new(8, 40, 428, 300));
        assert_eq!(scrolled_layout.items[0].entry.name, "App 01");
        assert!(scrolled_layout
            .items
            .iter()
            .any(|it| it.selected && it.entry.name == format!("App {:02}", visible)));
    }
}
