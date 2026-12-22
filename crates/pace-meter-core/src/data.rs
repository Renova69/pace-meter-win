// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Baptiste-Pasquier (original "Claude Code Usage" extension, MIT)
// SPDX-FileCopyrightText: 2026 Anton Katsarov <anton@katsarov.org>

use crate::paths::{live_file_path, paths_equal, state_file_path};
use chrono::DateTime;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::io;
use std::path::Path;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Normalized usage window (5-hour or 7-day).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UsageWindow {
    pub utilization: f64,
    pub resets_at_ms: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct AccountUsage {
    pub five_hour: Option<UsageWindow>,
    pub seven_day: Option<UsageWindow>,
}

/// Raw JSON format written by `pace-meter-tap` (identical schema to `statusline-tap.sh`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LiveFile {
    pub path: String,
    #[serde(rename = "updatedAt")]
    pub updated_at: i64,
    pub rate_limits: RawRateLimits,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct RawRateLimits {
    #[serde(default)]
    pub five_hour: Option<RawWindow>,
    #[serde(default)]
    pub seven_day: Option<RawWindow>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RawWindow {
    #[serde(default)]
    pub used_percentage: Option<f64>,
    #[serde(default)]
    pub resets_at: Option<Value>,
}

/// A single historical 5-hour reading persisted in `state/<name>.json`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct HistoryPoint {
    pub t: i64,
    pub usage: f64,
    #[serde(rename = "resetsAt")]
    pub resets_at: i64,
}

/// Persisted state file (`state/<name>.json`), matching `extension.js`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StateFile {
    pub path: String,
    #[serde(rename = "fiveHourHistory", default)]
    pub five_hour_history: Vec<HistoryPoint>,
}

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Converts a raw Claude Code statusline window (`used_percentage`, `resets_at` in s, ms, or ISO-8601)
/// into a normalized `UsageWindow`.
pub fn parse_raw_window(raw: &RawWindow) -> UsageWindow {
    let utilization = raw.used_percentage.unwrap_or(0.0);
    let resets_at_ms = raw.resets_at.as_ref().and_then(parse_resets_at_value);
    UsageWindow {
        utilization: if utilization.is_finite() {
            utilization
        } else {
            0.0
        },
        resets_at_ms,
    }
}

fn parse_resets_at_value(val: &Value) -> Option<i64> {
    match val {
        Value::Number(n) => {
            let v = n.as_f64()?;
            if !v.is_finite() {
                return None;
            }
            if v < 1e12 {
                Some((v * 1000.0).round() as i64)
            } else {
                Some(v.round() as i64)
            }
        }
        Value::String(s) => DateTime::parse_from_rfc3339(s)
            .ok()
            .map(|dt| dt.timestamp_millis()),
        _ => None,
    }
}

/// Reads and validates a live file for an expanded Claude Code directory.
pub fn read_live_file(expanded_dir: &str) -> Option<(AccountUsage, i64)> {
    let path = live_file_path(expanded_dir);
    let content = read_with_retry(&path).ok()?;
    let live: LiveFile = serde_json::from_str(&content).ok()?;
    if !paths_equal(&live.path, expanded_dir) {
        return None;
    }
    let five_hour = live.rate_limits.five_hour.as_ref().map(parse_raw_window);
    let seven_day = live.rate_limits.seven_day.as_ref().map(parse_raw_window);
    if five_hour.is_none() && seven_day.is_none() {
        return None;
    }
    Some((
        AccountUsage {
            five_hour,
            seven_day,
        },
        live.updated_at,
    ))
}

/// Reads just the `updatedAt` timestamp from a live file (for the Settings subtitle).
pub fn read_live_updated_at(expanded_dir: &str) -> Option<i64> {
    let path = live_file_path(expanded_dir);
    let content = read_with_retry(&path).ok()?;
    let val: Value = serde_json::from_str(&content).ok()?;
    val.get("updatedAt")?.as_i64()
}

/// Reads the persisted 5-hour history for an expanded directory.
pub fn load_state(expanded_dir: &str) -> Vec<HistoryPoint> {
    let path = state_file_path(expanded_dir);
    let Ok(content) = read_with_retry(&path) else {
        return Vec::new();
    };
    let Ok(state) = serde_json::from_str::<StateFile>(&content) else {
        return Vec::new();
    };
    if !paths_equal(&state.path, expanded_dir) {
        return Vec::new();
    }
    state
        .five_hour_history
        .into_iter()
        .filter(|h| h.usage.is_finite())
        .collect()
}

/// Atomically persists the 5-hour history for an expanded directory.
pub fn save_state(expanded_dir: &str, history: &[HistoryPoint]) -> io::Result<()> {
    let path = state_file_path(expanded_dir);
    let state = StateFile {
        path: expanded_dir.to_string(),
        five_hour_history: history.to_vec(),
    };
    let json = serde_json::to_string(&state)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    write_atomic(&path, json.as_bytes())
}

/// Atomically writes bytes to `dest` via a sibling temporary file + rename.
/// Includes a short retry loop on Windows for transient sharing violations
/// when the reader and writer touch the same live JSON simultaneously.
pub fn write_atomic(dest: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    let pid = std::process::id();
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let file_name = dest
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "file".to_string());
    let tmp_path = dest.with_file_name(format!(".{file_name}.{pid}.{nanos}.tmp"));

    fs::write(&tmp_path, bytes)?;

    let mut last_err = None;
    for attempt in 0..5 {
        match fs::rename(&tmp_path, dest) {
            Ok(()) => return Ok(()),
            Err(e) => {
                last_err = Some(e);
                if attempt < 4 {
                    thread::sleep(Duration::from_millis(15));
                }
            }
        }
    }

    let _ = fs::remove_file(&tmp_path);
    Err(last_err.unwrap_or_else(|| io::Error::other("atomic rename failed")))
}

fn read_with_retry(path: &Path) -> io::Result<String> {
    let mut last_err = None;
    for attempt in 0..3 {
        match fs::read_to_string(path) {
            Ok(s) => return Ok(s),
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Err(e),
            Err(e) => {
                last_err = Some(e);
                if attempt < 2 {
                    thread::sleep(Duration::from_millis(10));
                }
            }
        }
    }
    Err(last_err.unwrap_or_else(|| io::Error::other("read failed")))
}
