// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Anton Katsarov <anton@katsarov.org>

use directories::{BaseDirs, ProjectDirs};
use std::path::{Path, PathBuf};

/// Returns the user's home directory, falling back to `USERPROFILE` / `HOME`.
pub fn home_dir() -> PathBuf {
    if let Some(base) = BaseDirs::new() {
        return base.home_dir().to_path_buf();
    }
    if let Ok(profile) = std::env::var("USERPROFILE") {
        if !profile.is_empty() {
            return PathBuf::from(profile);
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        if !home.is_empty() {
            return PathBuf::from(home);
        }
    }
    PathBuf::from(".")
}

/// Root data/cache directory for live & state JSON files:
/// - Windows: `%LOCALAPPDATA%\pace-meter`
/// - Linux: `$XDG_CACHE_HOME/pace-meter` or `~/.cache/pace-meter`
pub fn data_dir() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
            if !local_app_data.is_empty() {
                return PathBuf::from(local_app_data).join("pace-meter");
            }
        }
    }
    if let Some(proj) = ProjectDirs::from("io.github.a-katsarov", "", "pace-meter") {
        return proj.cache_dir().to_path_buf();
    }
    home_dir().join(".cache").join("pace-meter")
}

/// Directory watched for statusline tap JSON outputs.
pub fn live_dir() -> PathBuf {
    data_dir().join("live")
}

/// Directory storing 5-hour history state files per account.
pub fn state_dir() -> PathBuf {
    data_dir().join("state")
}

/// Configuration file path:
/// - Windows: `%APPDATA%\pace-meter\config.json`
/// - Linux: `$XDG_CONFIG_HOME/pace-meter/config.json`
pub fn config_path() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        if let Ok(app_data) = std::env::var("APPDATA") {
            if !app_data.is_empty() {
                return PathBuf::from(app_data)
                    .join("pace-meter")
                    .join("config.json");
            }
        }
    }
    if let Some(proj) = ProjectDirs::from("io.github.a-katsarov", "", "pace-meter") {
        return proj.config_dir().join("config.json");
    }
    home_dir()
        .join(".config")
        .join("pace-meter")
        .join("config.json")
}

/// Default Claude Code config directory (`CLAUDE_CONFIG_DIR` or `~/.claude`).
pub fn default_claude_dir() -> String {
    if let Ok(dir) = std::env::var("CLAUDE_CONFIG_DIR") {
        let trimmed = dir.trim();
        if !trimmed.is_empty() {
            return normalize_display_path(trimmed);
        }
    }
    "~/.claude".to_string()
}

/// Expands `~`, `~/...`, `~\...`, and `%USERPROFILE%` into an absolute path string
/// with normalized OS separators and stripped trailing slashes (except drive root).
pub fn expand_path(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }

    let home = home_dir();
    let home_str = home.to_string_lossy();

    let expanded = if trimmed == "~" {
        home_str.to_string()
    } else if let Some(rest) = trimmed.strip_prefix("~/").or_else(|| trimmed.strip_prefix("~\\")) {
        home.join(rest).to_string_lossy().to_string()
    } else if trimmed.eq_ignore_ascii_case("%USERPROFILE%") {
        home_str.to_string()
    } else if trimmed.len() > 14
        && trimmed[..13].eq_ignore_ascii_case("%USERPROFILE%")
        && (trimmed.as_bytes()[13] == b'\\' || trimmed.as_bytes()[13] == b'/')
    {
        home.join(&trimmed[14..]).to_string_lossy().to_string()
    } else {
        trimmed.to_string()
    };

    clean_separators(&expanded)
}

/// Converts an expanded path back into a tidy `~/...` form when inside the user's home directory.
pub fn normalize_display_path(raw: &str) -> String {
    let full = expand_path(raw);
    if full.is_empty() {
        return String::new();
    }
    let home = clean_separators(&home_dir().to_string_lossy());
    if paths_equal(&full, &home) {
        return "~".to_string();
    }
    let prefix_slash = format!("{home}{}", std::path::MAIN_SEPARATOR);
    if starts_with_path(&full, &prefix_slash) {
        let rest = &full[prefix_slash.len()..];
        return format!("~/{}", rest.replace('\\', "/"));
    }
    full
}

/// Normalizes path separators for the current OS and trims trailing slashes.
pub fn clean_separators(path: &str) -> String {
    let sep = std::path::MAIN_SEPARATOR;
    let normalized = if cfg!(windows) {
        path.replace('/', "\\")
    } else {
        path.replace('\\', "/")
    };

    // Strip trailing separators while preserving root ("/" or "C:\").
    let mut s = normalized;
    while s.len() > 1 && s.ends_with(sep) {
        if cfg!(windows) && s.len() == 3 && s.as_bytes()[1] == b':' {
            break;
        }
        s.pop();
    }
    s
}

/// Compares two expanded directory paths (case-insensitive on Windows).
pub fn paths_equal(a: &str, b: &str) -> bool {
    let na = clean_separators(a);
    let nb = clean_separators(b);
    if cfg!(windows) {
        na.eq_ignore_ascii_case(&nb)
    } else {
        na == nb
    }
}

fn starts_with_path(path: &str, prefix: &str) -> bool {
    if path.len() < prefix.len() {
        return false;
    }
    if cfg!(windows) {
        path[..prefix.len()].eq_ignore_ascii_case(prefix)
    } else {
        path.starts_with(prefix)
    }
}

/// Derives a friendly fallback account name from the folder basename (e.g. `~/.claude` -> `claude`).
pub fn folder_name(raw_path: &str) -> String {
    let expanded = expand_path(raw_path);
    let base = Path::new(&expanded)
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| expanded.clone());
    let trimmed = base.trim_start_matches('.');
    if trimmed.is_empty() {
        base
    } else {
        trimmed.to_string()
    }
}

/// Deterministic filename for live and state JSON files.
/// Mirrors `extension.js` and `statusline-tap.sh`: runs of characters outside
/// `[A-Za-z0-9_.-]` collapse into a single `_`. On Windows, lowercased first so
/// `C:\Users\Alice\.claude` and `c:\users\alice\.claude` resolve to the same file.
pub fn data_file_name(expanded_dir: &str) -> String {
    let cleaned = clean_separators(expanded_dir);
    let source = if cfg!(windows) {
        cleaned.to_ascii_lowercase()
    } else {
        cleaned
    };

    let mut out = String::with_capacity(source.len() + 5);
    let mut prev_underscore = false;
    for ch in source.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' || ch == '.' || ch == '-' {
            out.push(ch);
            prev_underscore = false;
        } else if !prev_underscore {
            out.push('_');
            prev_underscore = true;
        }
    }
    if out.is_empty() {
        out.push_str("default");
    }
    out.push_str(".json");
    out
}

pub fn live_file_path(expanded_dir: &str) -> PathBuf {
    live_dir().join(data_file_name(expanded_dir))
}

pub fn state_file_path(expanded_dir: &str) -> PathBuf {
    state_dir().join(data_file_name(expanded_dir))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_file_name_sanitizes_runs() {
        let name = data_file_name("/home/alice/.claude-work");
        assert_eq!(name, "_home_alice_.claude-work.json");
    }

    #[test]
    fn folder_name_strips_leading_dots() {
        assert_eq!(folder_name("~/.claude"), "claude");
        assert_eq!(folder_name("/tmp/.claude-work/"), "claude-work");
    }
}
