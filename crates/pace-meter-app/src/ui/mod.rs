// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Baptiste-Pasquier (original "Claude Code Usage" extension, MIT)
// SPDX-FileCopyrightText: 2026 Anton Katsarov <anton@katsarov.org>

pub mod flyout;
pub mod meters;
pub mod mini_bar;
pub mod settings;

use crate::tray::work_area_logical;
use crate::ui::flyout::{draw_flyout, FLYOUT_MIN_HEIGHT, FLYOUT_WIDTH};
use crate::ui::meters::apply_dark_theme;
use crate::ui::mini_bar::{draw_mini_bar_viewport, MiniBarIconCache, MINI_BAR_HEIGHT};
use crate::ui::settings::{draw_settings_viewport, SettingsUiState};
use crate::watcher::{request_all_repaints, SharedState};
use eframe::egui::{self, Pos2, Vec2, ViewportBuilder, ViewportCommand, ViewportId, WindowLevel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub fn mini_bar_viewport_id() -> ViewportId {
    ViewportId::from_hash_of("pace_meter_mini_bar")
}

pub fn settings_viewport_id() -> ViewportId {
    ViewportId::from_hash_of("pace_meter_settings")
}

pub struct PaceMeterApp {
    shared: Arc<Mutex<SharedState>>,
    mini_bar_icon_cache: Arc<Mutex<MiniBarIconCache>>,
    settings_ui: Arc<Mutex<SettingsUiState>>,
    last_flyout_height: f32,
    theme_applied: bool,
    hidden_grace_frames: u8,
}

impl PaceMeterApp {
    pub fn new(shared: Arc<Mutex<SharedState>>) -> Self {
        Self {
            shared,
            mini_bar_icon_cache: Arc::new(Mutex::new(MiniBarIconCache::default())),
            settings_ui: Arc::new(Mutex::new(SettingsUiState::default())),
            last_flyout_height: FLYOUT_MIN_HEIGHT,
            theme_applied: false,
            hidden_grace_frames: 0,
        }
    }

    fn compute_flyout_position(
        &self,
        ctx: &egui::Context,
        anchor: Option<[f32; 2]>,
        height: f32,
    ) -> Pos2 {
        let scale = ctx.pixels_per_point().max(1.0);
        let work_area = work_area_logical(scale).unwrap_or_else(|| {
            let monitor = ctx
                .input(|i| i.viewport().monitor_size)
                .unwrap_or(Vec2::new(1920.0, 1080.0));
            [0.0, 0.0, monitor.x, (monitor.y - 48.0).max(200.0)]
        });
        let [wa_left, wa_top, wa_right, wa_bottom] = work_area;
        let margin = 10.0;

        let (raw_x, raw_y) = if let Some([ax, ay]) = anchor {
            let x = ax - FLYOUT_WIDTH * 0.5;
            // Open above the anchor if near the bottom half of the screen, else below it
            let y = if ay > (wa_top + wa_bottom) * 0.5 {
                ay - height - margin
            } else {
                ay + MINI_BAR_HEIGHT + margin
            };
            (x, y)
        } else {
            // Default: bottom-right above the Windows 10 system tray
            (wa_right - FLYOUT_WIDTH - margin, wa_bottom - height - margin)
        };

        let x = raw_x.clamp(wa_left + margin, (wa_right - FLYOUT_WIDTH - margin).max(wa_left));
        let y = raw_y.clamp(wa_top + margin, (wa_bottom - height - margin).max(wa_top));
        Pos2::new(x, y)
    }

    fn default_mini_bar_position(ctx: &egui::Context) -> Pos2 {
        let scale = ctx.pixels_per_point().max(1.0);
        let work_area = work_area_logical(scale).unwrap_or_else(|| {
            let monitor = ctx
                .input(|i| i.viewport().monitor_size)
                .unwrap_or(Vec2::new(1920.0, 1080.0));
            [0.0, 0.0, monitor.x, (monitor.y - 48.0).max(200.0)]
        });
        let [_wa_left, _wa_top, wa_right, wa_bottom] = work_area;
        Pos2::new((wa_right - 160.0).max(16.0), (wa_bottom - MINI_BAR_HEIGHT - 10.0).max(16.0))
    }
}

impl eframe::App for PaceMeterApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        egui::Rgba::TRANSPARENT.to_array()
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if !self.theme_applied {
            apply_dark_theme(ctx);
            self.theme_applied = true;
        }

        let (quit, flyout_visible, mini_bar_visible, settings_open, saved_mini_pos) = {
            let s = self.shared.lock().unwrap();
            (
                s.quit_requested,
                s.flyout_visible,
                s.mini_bar_visible,
                s.settings_open,
                s.config.mini_bar_pos,
            )
        };

        if quit {
            ctx.send_viewport_cmd(ViewportCommand::Close);
            return;
        }

        // Intercept OS close (Alt+F4) on the flyout: hide to tray on Windows instead of quitting.
        if ctx.input(|i| i.viewport().close_requested()) {
            if cfg!(windows) {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                {
                    let mut s = self.shared.lock().unwrap();
                    s.flyout_visible = false;
                }
                ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            } else {
                let mut s = self.shared.lock().unwrap();
                s.quit_requested = true;
            }
            return;
        }

        // ── Deferred Viewport 1: Optional Always-On-Top Mini Bar ───────────────
        if mini_bar_visible {
            let init_pos = saved_mini_pos
                .map(|[x, y]| Pos2::new(x, y))
                .unwrap_or_else(|| Self::default_mini_bar_position(ctx));
            let builder = ViewportBuilder::default()
                .with_title("Pace Meter Mini Bar")
                .with_inner_size([140.0, MINI_BAR_HEIGHT])
                .with_position(init_pos)
                .with_decorations(false)
                .with_resizable(false)
                .with_transparent(true)
                .with_taskbar(false)
                .with_window_level(WindowLevel::AlwaysOnTop);

            let shared_clone = Arc::clone(&self.shared);
            let cache_clone = Arc::clone(&self.mini_bar_icon_cache);
            ctx.show_viewport_deferred(mini_bar_viewport_id(), builder, move |ctx, _class| {
                apply_dark_theme(ctx);
                draw_mini_bar_viewport(ctx, &shared_clone, &cache_clone);
            });
        }

        // ── Deferred Viewport 2: Settings Window ───────────────────────────────
        if settings_open {
            let builder = ViewportBuilder::default()
                .with_title("Pace Meter Settings")
                .with_inner_size([540.0, 620.0])
                .with_min_inner_size([440.0, 420.0])
                .with_resizable(true);

            let shared_clone = Arc::clone(&self.shared);
            let ui_clone = Arc::clone(&self.settings_ui);
            ctx.show_viewport_deferred(settings_viewport_id(), builder, move |ctx, _class| {
                apply_dark_theme(ctx);
                draw_settings_viewport(ctx, &shared_clone, &ui_clone);
            });
        }

        // ── Root Viewport: Flyout Popup ────────────────────────────────────────
        if !flyout_visible {
            // Stay 1x1 transparent for 2 frames so newly spawned deferred viewports
            // (Mini Bar / Settings) finish creating cleanly, then hide Root completely.
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(Vec2::new(1.0, 1.0)));
            if self.hidden_grace_frames < 2 {
                self.hidden_grace_frames += 1;
                ctx.request_repaint();
            } else {
                self.hidden_grace_frames = 0;
                ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            }
            return;
        }
        self.hidden_grace_frames = 0;

        let actions = {
            let mut s = self.shared.lock().unwrap();
            draw_flyout(ctx, &mut s)
        };

        let height_changed = (actions.desired_height - self.last_flyout_height).abs() > 2.0;
        if height_changed {
            self.last_flyout_height = actions.desired_height;
        }
        ctx.send_viewport_cmd(ViewportCommand::InnerSize(Vec2::new(
            FLYOUT_WIDTH,
            self.last_flyout_height,
        )));

        let (needs_reposition, anchor, opened_at) = {
            let mut s = self.shared.lock().unwrap();
            let flag = s.flyout_needs_reposition || height_changed;
            s.flyout_needs_reposition = false;
            (flag, s.flyout_anchor, s.flyout_opened_at)
        };
        if needs_reposition {
            let pos = self.compute_flyout_position(ctx, anchor, self.last_flyout_height);
            ctx.send_viewport_cmd(ViewportCommand::OuterPosition(pos));
        }

        // Auto-hide the flyout on Windows when the user clicks outside it (after a brief grace window)
        let focus_lost = cfg!(windows)
            && ctx.input(|i| i.viewport().focused == Some(false))
            && opened_at
                .map(|t| t.elapsed() > Duration::from_millis(350))
                .unwrap_or(true);

        if actions.refresh {
            {
                let mut s = self.shared.lock().unwrap();
                s.refresh_all();
            }
            request_all_repaints(ctx);
        }

        if actions.toggle_mini_bar {
            {
                let mut s = self.shared.lock().unwrap();
                let next = !s.mini_bar_visible;
                s.set_mini_bar_visible(next);
            }
            request_all_repaints(ctx);
        }

        if actions.open_settings {
            {
                let mut s = self.shared.lock().unwrap();
                s.settings_open = true;
                if cfg!(windows) {
                    s.flyout_visible = false;
                }
            }
            request_all_repaints(ctx);
        }

        if (actions.hide_flyout || focus_lost) && cfg!(windows) {
            {
                let mut s = self.shared.lock().unwrap();
                s.flyout_visible = false;
            }
            ctx.send_viewport_cmd(ViewportCommand::Visible(false));
        }
    }
}
