// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Baptiste-Pasquier (original "Claude Code Usage" extension, MIT)
// SPDX-FileCopyrightText: 2026 Anton Katsarov <anton@katsarov.org>
//
// Pace Meter for Claude Code — Windows 10 Rust port.
// Not affiliated with or endorsed by Anthropic.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod autostart;
mod icon;
mod tray;
mod ui;
mod watcher;

use crate::icon::render_builtin_icon;
use crate::tray::spawn_tray;
use crate::ui::flyout::{FLYOUT_MIN_HEIGHT, FLYOUT_WIDTH};
use crate::ui::PaceMeterApp;
use crate::watcher::{spawn_background_engine, SharedState};
use eframe::egui::{IconData, ViewportBuilder, WindowLevel};
use pace_meter_core::Config;
use std::sync::{Arc, Mutex};

fn main() -> eframe::Result<()> {
    let config = Config::load();
    let start_visible = !cfg!(windows) || config.show_mini_bar;
    let initial_size = if cfg!(windows) {
        [1.0, 1.0]
    } else {
        [FLYOUT_WIDTH, FLYOUT_MIN_HEIGHT]
    };

    let shared = Arc::new(Mutex::new(SharedState::new(config)));

    let icon_size = 32;
    let icon_rgba = render_builtin_icon(icon_size, [0xe0, 0xe0, 0xe5]);

    let native_options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_title("Pace Meter for Claude Code")
            .with_inner_size(initial_size)
            .with_decorations(false)
            .with_resizable(false)
            .with_transparent(true)
            .with_taskbar(!cfg!(windows))
            .with_visible(start_visible)
            .with_window_level(WindowLevel::AlwaysOnTop)
            .with_icon(IconData {
                rgba: icon_rgba,
                width: icon_size,
                height: icon_size,
            }),
        ..Default::default()
    };

    eframe::run_native(
        "Pace Meter for Claude Code",
        native_options,
        Box::new(move |cc| {
            let ctx = cc.egui_ctx.clone();
            let tray_handle = spawn_tray(Arc::clone(&shared), ctx.clone());
            {
                let mut s = shared.lock().unwrap();
                s.tray = Some(tray_handle);
                s.push_tray_update();
            }
            spawn_background_engine(Arc::clone(&shared), ctx);

            Ok(Box::new(PaceMeterApp::new(shared)))
        }),
    )
}
