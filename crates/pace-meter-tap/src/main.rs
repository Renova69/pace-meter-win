// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Anton Katsarov <anton@katsarov.org>
//
// Status line tap for Pace Meter (Windows 10 / cross-platform Rust port).
//
// Claude Code pipes a JSON object to its statusLine command on stdin; for
// Pro, Max, Ultra, and Team subscribers it includes `rate_limits` (5-hour and
// 7-day windows). This tiny binary saves that object atomically to the live
// directory watched by `pace-meter.exe`, and forwards the exact stdin payload
// to any downstream status line command passed as trailing arguments.
//
// Usage in Claude Code settings.json:
//   "statusLine": {
//     "type": "command",
//     "command": "C:\\path\\to\\pace-meter-tap.exe"
//   }
// Or chained with an existing status line command:
//   "command": "C:\\path\\to\\pace-meter-tap.exe your-statusline-cmd --flag"

use pace_meter_core::data::{now_ms, write_atomic};
use pace_meter_core::paths::{default_claude_dir, expand_path, live_file_path};
use serde_json::{json, Value};
use std::env;
use std::io::{self, Read, Write};
use std::process::{Command, ExitCode, Stdio};

fn main() -> ExitCode {
    let mut input = Vec::new();
    if io::stdin().read_to_end(&mut input).is_err() {
        return ExitCode::SUCCESS;
    }

    let raw_args: Vec<String> = env::args().skip(1).collect();
    let (dir_override, downstream) = parse_args(&raw_args);

    record_limits(&input, dir_override.as_deref());

    if let Some((program, args)) = downstream.split_first() {
        return forward_to_downstream(program, args, &input);
    }

    ExitCode::SUCCESS
}

/// Supports optional `--dir <claude-config-dir>` before the downstream command.
fn parse_args(args: &[String]) -> (Option<String>, &[String]) {
    if args.len() >= 2 && args[0] == "--dir" {
        let dir = Some(args[1].clone());
        let rest = &args[2..];
        if let Some(first) = rest.first() {
            if first == "--" {
                return (dir, &rest[1..]);
            }
        }
        return (dir, rest);
    }
    if let Some(first) = args.first() {
        if first == "--" {
            return (None, &args[1..]);
        }
    }
    (None, args)
}

fn record_limits(input: &[u8], dir_override: Option<&str>) {
    let Ok(val) = serde_json::from_slice::<Value>(input) else {
        return;
    };
    let Some(limits) = val.get("rate_limits") else {
        return;
    };
    if limits.is_null() {
        return;
    }

    let raw_dir = dir_override
        .map(str::to_string)
        .unwrap_or_else(default_claude_dir);
    let expanded = expand_path(&raw_dir);
    if expanded.is_empty() {
        return;
    }

    let payload = json!({
        "path": expanded,
        "updatedAt": now_ms(),
        "rate_limits": limits,
    });

    if let Ok(bytes) = serde_json::to_vec(&payload) {
        let dest = live_file_path(&expanded);
        let _ = write_atomic(&dest, &bytes);
    }
}

fn forward_to_downstream(program: &str, args: &[String], input: &[u8]) -> ExitCode {
    let mut child = match Command::new(program)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .spawn()
    {
        Ok(c) => c,
        Err(err) => {
            let _ = writeln!(io::stderr(), "pace-meter-tap: failed to spawn '{program}': {err}");
            return ExitCode::from(1);
        }
    };

    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(input);
    }

    match child.wait() {
        Ok(status) => {
            let code = status.code().unwrap_or(1);
            ExitCode::from((code.clamp(0, 255)) as u8)
        }
        Err(_) => ExitCode::from(1),
    }
}
