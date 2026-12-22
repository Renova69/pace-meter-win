// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Baptiste-Pasquier (original "Claude Code Usage" extension, MIT)
// SPDX-FileCopyrightText: 2026 Anton Katsarov <anton@katsarov.org>

use crate::autostart;
use crate::icon::render_tray_icon;
use crate::tray::{TrayHandle, TrayUpdate};
use crate::ui::{mini_bar_viewport_id, settings_viewport_id};
use eframe::egui;
use notify::{Config as NotifyConfig, RecommendedWatcher, RecursiveMode, Watcher};
use pace_meter_core::config::{AccountConfig, Config};
use pace_meter_core::data::{load_state, now_ms, read_live_file, save_state};
use pace_meter_core::pace::{
    build_account_snapshot, build_combined_snapshot, record_history, AccountSnapshot,
    CombinedSnapshot,
};
use pace_meter_core::paths::live_dir;
use pace_meter_core::{AccountUsage, HistoryPoint};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct AccountRuntime {
    pub config: AccountConfig,
    pub expanded_dir: String,
    pub usage: Option<AccountUsage>,
    pub updated_at: i64,
    pub loaded: bool,
    pub history: Vec<HistoryPoint>,
}

impl AccountRuntime {
    pub fn from_config(config: AccountConfig) -> Self {
        let expanded_dir = config.expanded_dir();
        let history = load_state(&expanded_dir);
        Self {
            config,
            expanded_dir,
            usage: None,
            updated_at: 0,
            loaded: false,
            history,
        }
    }

    pub fn refresh_from_disk(&mut self) {
        if let Some((usage, updated_at)) = read_live_file(&self.expanded_dir) {
            if updated_at > self.updated_at {
                self.usage = Some(usage);
                self.updated_at = updated_at;
                if record_history(&mut self.history, usage.five_hour, updated_at) {
                    let _ = save_state(&self.expanded_dir, &self.history);
                }
            }
        }
        self.loaded = true;
    }
}

pub struct SharedState {
    pub config: Config,
    pub accounts: Vec<AccountRuntime>,
    pub snapshots: Vec<AccountSnapshot>,
    pub combined: Option<CombinedSnapshot>,

    // Window & UI coordination
    pub flyout_visible: bool,
    pub flyout_anchor: Option<[f32; 2]>,
    pub flyout_needs_reposition: bool,
    pub flyout_opened_at: Option<Instant>,
    pub mini_bar_visible: bool,
    pub settings_open: bool,
    pub quit_requested: bool,
    pub toast: Option<(String, Instant)>,
    pub tray: Option<TrayHandle>,
}

impl SharedState {
    #[cfg_attr(not(windows), allow(unused_mut))]
    pub fn new(mut config: Config) -> Self {
        // Keep config flag aligned with actual Windows registry state at startup.
        #[cfg(windows)]
        {
            config.start_with_windows = autostart::is_autostart_enabled();
        }
        let mini_bar_visible = config.show_mini_bar;
        // On Windows, start quietly in the tray (plus optional mini bar).
        // On Linux/macOS (dev preview without native tray), open the flyout immediately.
        let flyout_visible = !cfg!(windows);

        let mut state = Self {
            config,
            accounts: Vec::new(),
            snapshots: Vec::new(),
            combined: None,
            flyout_visible,
            flyout_anchor: None,
            flyout_needs_reposition: true,
            flyout_opened_at: if flyout_visible {
                Some(Instant::now())
            } else {
                None
            },
            mini_bar_visible,
            settings_open: false,
            quit_requested: false,
            toast: None,
            tray: None,
        };
        state.rebuild_accounts();
        state.refresh_all();
        state
    }

    pub fn set_toast(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), Instant::now()));
    }

    pub fn active_toast(&mut self) -> Option<&str> {
        if let Some((_, at)) = self.toast {
            if at.elapsed() > Duration::from_secs(3) {
                self.toast = None;
            }
        }
        self.toast.as_ref().map(|(m, _)| m.as_str())
    }

    pub fn rebuild_accounts(&mut self) {
        self.config.sanitize();
        self.accounts = self
            .config
            .accounts
            .iter()
            .cloned()
            .map(AccountRuntime::from_config)
            .collect();
    }

    pub fn refresh_all(&mut self) {
        for account in &mut self.accounts {
            account.refresh_from_disk();
        }
        self.recompute_snapshots();
    }

    pub fn recompute_snapshots(&mut self) {
        let now = now_ms();
        let mut snaps = Vec::with_capacity(self.accounts.len());
        let mut shares = Vec::new();

        for acc in &self.accounts {
            let (snap, share) = build_account_snapshot(
                &acc.config,
                acc.usage,
                acc.updated_at,
                acc.loaded,
                &acc.history,
                now,
            );
            snaps.push(snap);
            if let Some(s) = share {
                shares.push(s);
            }
        }

        self.combined = build_combined_snapshot(&shares, now);
        self.snapshots = snaps;
        self.push_tray_update();
    }

    pub fn save_config(&mut self) {
        self.config.sanitize();
        if let Err(e) = self.config.save() {
            self.set_toast(format!("Failed to save config: {e}"));
        }
        self.push_tray_update();
    }

    pub fn set_mini_bar_visible(&mut self, visible: bool) {
        self.mini_bar_visible = visible;
        self.config.show_mini_bar = visible;
        self.save_config();
    }

    pub fn set_start_with_windows(&mut self, enabled: bool) {
        match autostart::set_autostart(enabled) {
            Ok(()) => {
                self.config.start_with_windows = enabled;
                self.save_config();
            }
            Err(err) => {
                self.set_toast(err);
            }
        }
    }

    pub fn build_tray_update(&self) -> TrayUpdate {
        let size = 32;
        let rgba = render_tray_icon(&self.snapshots, self.combined.as_ref(), size);
        let tooltip = self.build_tooltip();
        TrayUpdate {
            rgba,
            size,
            tooltip,
            mini_bar_checked: self.mini_bar_visible,
            autostart_checked: self.config.start_with_windows,
        }
    }

    pub fn push_tray_update(&self) {
        if let Some(tray) = &self.tray {
            tray.send(self.build_tray_update());
        }
    }

    /// Windows `NOTIFYICONDATAW.szTip` accepts up to 127 chars. Keep the tooltip concise & informative.
    pub fn build_tooltip(&self) -> String {
        let mut lines = vec!["Pace Meter for Claude Code".to_string()];
        for snap in &self.snapshots {
            let mut line = format!("{}: {}", snap.name, snap.panel_text);
            if let Some(seven) = &snap.seven_day {
                if let Some(pace) = &seven.pace_text {
                    line.push_str(&format!(" ({pace})"));
                }
            }
            lines.push(line);
        }
        if let Some(combined) = &self.combined {
            let pct = combined.meter.usage.round() as i64;
            if let Some(pace) = &combined.meter.pace_text {
                lines.push(format!("Combined 7d: {pct}% ({pace})"));
            } else {
                lines.push(format!("Combined 7d: {pct}%"));
            }
        }
        let mut joined = lines.join("\n");
        if joined.chars().count() > 124 {
            joined = joined.chars().take(123).collect::<String>() + "…";
        }
        joined
    }
}

pub fn request_all_repaints(ctx: &egui::Context) {
    ctx.request_repaint();
    ctx.request_repaint_of(egui::ViewportId::ROOT);
    ctx.request_repaint_of(mini_bar_viewport_id());
    ctx.request_repaint_of(settings_viewport_id());
}

/// Spawns the background live-directory watcher (500ms debounce, matching `extension.js`)
/// and periodic timer thread that keeps both the Windows tray icon and open egui viewports fresh.
pub fn spawn_background_engine(state: Arc<Mutex<SharedState>>, ctx: egui::Context) {
    thread::Builder::new()
        .name("pace-meter-watcher".to_string())
        .spawn(move || {
            let dir = live_dir();
            let _ = std::fs::create_dir_all(&dir);

            let (fs_tx, fs_rx) = mpsc::channel();
            let _watcher: Option<RecommendedWatcher> =
                match RecommendedWatcher::new(fs_tx, NotifyConfig::default()) {
                    Ok(mut w) => {
                        let _ = w.watch(&dir, RecursiveMode::NonRecursive);
                        Some(w)
                    }
                    Err(_) => None,
                };

            let mut last_tick = Instant::now();
            let mut pending_debounce: Option<Instant> = None;

            loop {
                let (quit, refresh_secs) = {
                    let s = state.lock().unwrap();
                    (s.quit_requested, s.config.refresh_interval.clamp(10, 600))
                };
                if quit {
                    break;
                }

                // Drain any filesystem events from `notify`
                match fs_rx.recv_timeout(Duration::from_millis(200)) {
                    Ok(Ok(_event)) => {
                        pending_debounce = Some(Instant::now());
                        // Drain queued bursts quickly
                        while fs_rx.try_recv().is_ok() {
                            pending_debounce = Some(Instant::now());
                        }
                    }
                    Ok(Err(_)) | Err(mpsc::RecvTimeoutError::Timeout) => {}
                    Err(mpsc::RecvTimeoutError::Disconnected) => {}
                }

                let mut should_refresh = false;
                if let Some(at) = pending_debounce {
                    if at.elapsed() >= Duration::from_millis(500) {
                        pending_debounce = None;
                        should_refresh = true;
                    }
                }

                if last_tick.elapsed() >= Duration::from_secs(refresh_secs) {
                    last_tick = Instant::now();
                    should_refresh = true;
                }

                if should_refresh {
                    {
                        let mut s = state.lock().unwrap();
                        if s.quit_requested {
                            break;
                        }
                        s.refresh_all();
                    }
                    request_all_repaints(&ctx);
                }
            }
        })
        .ok();
}
