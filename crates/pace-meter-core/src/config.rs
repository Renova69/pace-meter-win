// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Baptiste-Pasquier (original "Claude Code Usage" extension, MIT)
// SPDX-FileCopyrightText: 2026 Anton Katsarov <anton@katsarov.org>

use crate::data::write_atomic;
use crate::paths::{config_path, default_claude_dir, expand_path, folder_name};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io;

/// Claude Code subscription plan and its weekly limit weight relative to Pro.
/// Matches `PLANS` in `extension.js` and `prefs.js`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum Plan {
    #[default]
    Pro,
    Max,
    Ultra,
    TeamStandard,
    TeamPremium,
}

impl Plan {
    pub const ALL: [Plan; 5] = [
        Plan::Pro,
        Plan::Max,
        Plan::Ultra,
        Plan::TeamStandard,
        Plan::TeamPremium,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Plan::Pro => "Pro",
            Plan::Max => "Max",
            Plan::Ultra => "Ultra",
            Plan::TeamStandard => "Team Standard",
            Plan::TeamPremium => "Team Premium",
        }
    }

    pub fn weight(self) -> f64 {
        match self {
            Plan::Pro | Plan::TeamStandard => 1.0,
            Plan::Max | Plan::TeamPremium => 5.0,
            Plan::Ultra => 10.0,
        }
    }

    pub fn weight_int(self) -> u32 {
        match self {
            Plan::Pro | Plan::TeamStandard => 1,
            Plan::Max | Plan::TeamPremium => 5,
            Plan::Ultra => 10,
        }
    }

    /// Header label in the flyout: "Ultra · 10x", "Max · 5x", "Pro".
    pub fn header_label(self) -> String {
        let w = self.weight_int();
        if w > 1 {
            format!("{} · {}x", self.label(), w)
        } else {
            self.label().to_string()
        }
    }

    /// Dropdown label in Settings: "Ultra (10x)", "Max (5x)", "Pro".
    pub fn combo_label(self) -> String {
        let w = self.weight_int();
        if w > 1 {
            format!("{} ({}x)", self.label(), w)
        } else {
            self.label().to_string()
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum DisplayMode {
    Text,
    Bar,
    #[default]
    Both,
}

impl DisplayMode {
    pub const ALL: [DisplayMode; 3] = [DisplayMode::Text, DisplayMode::Bar, DisplayMode::Both];

    pub fn label(self) -> &'static str {
        match self {
            DisplayMode::Text => "Text (percentage)",
            DisplayMode::Bar => "Progress Bar",
            DisplayMode::Both => "Both",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountConfig {
    #[serde(default)]
    pub name: String,
    pub path: String,
    #[serde(default)]
    pub plan: Plan,
}

impl AccountConfig {
    pub fn expanded_dir(&self) -> String {
        expand_path(&self.path)
    }

    pub fn display_name(&self) -> String {
        let trimmed = self.name.trim();
        if !trimmed.is_empty() {
            trimmed.to_string()
        } else {
            folder_name(&self.path)
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// How often to re-read live data and recompute time-based estimates, in seconds (10..=600).
    pub refresh_interval: u64,
    /// How to display usage in the mini bar: text, bar, or both.
    pub display_mode: DisplayMode,
    /// Whether to show the Pace Meter icon in the mini bar.
    pub show_icon: bool,
    /// Optional path to a custom image for the icon (empty = built-in icon).
    pub panel_icon: String,
    /// Whether the optional always-on-top mini bar is shown.
    pub show_mini_bar: bool,
    /// Last saved logical screen position `[x, y]` for the floating mini bar.
    pub mini_bar_pos: Option<[f32; 2]>,
    /// Whether to start Pace Meter automatically when signing in to Windows.
    pub start_with_windows: bool,
    /// Claude Code config folders to track.
    pub accounts: Vec<AccountConfig>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            refresh_interval: 60,
            display_mode: DisplayMode::Both,
            show_icon: true,
            panel_icon: String::new(),
            show_mini_bar: true,
            mini_bar_pos: None,
            start_with_windows: false,
            accounts: vec![AccountConfig {
                name: String::new(),
                path: default_claude_dir(),
                plan: Plan::Pro,
            }],
        }
    }
}

impl Config {
    pub fn load() -> Self {
        let path = config_path();
        let mut cfg = match fs::read_to_string(&path) {
            Ok(text) => serde_json::from_str::<Config>(&text).unwrap_or_default(),
            Err(_) => Config::default(),
        };
        cfg.sanitize();
        cfg
    }

    pub fn save(&self) -> io::Result<()> {
        let mut copy = self.clone();
        copy.sanitize();
        let json = serde_json::to_string_pretty(&copy)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        write_atomic(&config_path(), json.as_bytes())
    }

    pub fn sanitize(&mut self) {
        self.refresh_interval = self.refresh_interval.clamp(10, 600);
        self.accounts.retain(|a| !a.path.trim().is_empty());
        if self.accounts.is_empty() {
            self.accounts.push(AccountConfig {
                name: String::new(),
                path: default_claude_dir(),
                plan: Plan::Pro,
            });
        }
    }
}
