// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Baptiste-Pasquier (original "Claude Code Usage" extension, MIT)
// SPDX-FileCopyrightText: 2026 Anton Katsarov <anton@katsarov.org>

use crate::ui::meters::{BG_CARD, COLOR_UNDER, TEXT_MUTED, TEXT_PRIMARY, TEXT_SECTION};
use crate::watcher::{request_all_repaints, SharedState};
use eframe::egui::{self, CornerRadius, Frame, Margin, RichText, Stroke};
use pace_meter_core::config::{AccountConfig, DisplayMode, Plan};
use pace_meter_core::data::read_live_updated_at;
use pace_meter_core::pace::format_datetime;
use pace_meter_core::paths::{
    expand_path, folder_name, home_dir, normalize_display_path, paths_equal,
};
use std::path::Path;
use std::sync::{Arc, Mutex};

#[derive(Default)]
pub struct SettingsUiState {
    pub new_folder_input: String,
    pub path_drafts: Vec<String>,
    pub name_drafts: Vec<String>,
}

/// Computes the ready-to-use `pace-meter-tap` command path next to the running `pace-meter` binary.
fn tap_command_for_settings() -> String {
    let bin_name = if cfg!(windows) {
        "pace-meter-tap.exe"
    } else {
        "pace-meter-tap"
    };
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let candidate = dir.join(bin_name);
            let s = candidate.to_string_lossy().to_string();
            return if s.contains(' ') {
                format!("\"{s}\"")
            } else {
                s
            };
        }
    }
    bin_name.to_string()
}

fn describe_live_data(path: &str) -> String {
    let dir = expand_path(path);
    match read_live_updated_at(&dir) {
        Some(ts) => format!("last data {}", format_datetime(ts)),
        None => "no status line data yet".to_string(),
    }
}

/// Renders the Settings window (deferred viewport) mirroring `prefs.js` plus Windows 10 options.
pub fn draw_settings_viewport(
    ctx: &egui::Context,
    shared: &Arc<Mutex<SharedState>>,
    ui_state: &Arc<Mutex<SettingsUiState>>,
) {
    let (open, quit) = {
        let s = shared.lock().unwrap();
        (s.settings_open, s.quit_requested)
    };

    if !open || quit || ctx.input(|i| i.viewport().close_requested()) {
        if ctx.input(|i| i.viewport().close_requested()) {
            let mut s = shared.lock().unwrap();
            s.settings_open = false;
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        return;
    }

    let mut accounts_dirty = false;
    let mut config_dirty = false;
    let mut pending_autostart: Option<bool> = None;
    let mut pending_mini_bar: Option<bool> = None;

    egui::CentralPanel::default()
        .frame(Frame::NONE.fill(BG_CARD).inner_margin(Margin::same(16)))
        .show(ctx, |ui| {
            let mut s = shared.lock().unwrap();
            let mut draft = ui_state.lock().unwrap();

            // Sync draft vectors if account count changed
            if draft.path_drafts.len() != s.config.accounts.len() {
                draft.path_drafts = s.config.accounts.iter().map(|a| a.path.clone()).collect();
                draft.name_drafts = s.config.accounts.iter().map(|a| a.name.clone()).collect();
            }

            if let Some(toast) = s.active_toast().map(str::to_string) {
                Frame::NONE
                    .fill(egui::Color32::from_rgb(38, 56, 46))
                    .corner_radius(CornerRadius::same(6))
                    .stroke(Stroke::new(1.0_f32, COLOR_UNDER))
                    .inner_margin(Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        ui.label(RichText::new(toast).size(12.0).color(TEXT_PRIMARY));
                    });
                ui.add_space(8.0);
            }

            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 10.0;

                // ── Accounts ───────────────────────────────────────────────────
                ui.label(RichText::new("Accounts").size(16.0).strong().color(TEXT_PRIMARY));
                ui.label(
                    RichText::new(
                        "Claude Code config folders to track (CLAUDE_CONFIG_DIR, default ~/.claude). \
                         Set the plan of each account: it sets its weight in the combined weekly view.",
                    )
                    .size(12.0)
                    .color(TEXT_MUTED),
                );

                let mut swap_up: Option<usize> = None;
                let mut remove_idx: Option<usize> = None;
                let mut toast_msg: Option<String> = None;
                let count = s.config.accounts.len();

                for idx in 0..count {
                    let acc = s.config.accounts[idx].clone();
                    let title = acc.display_name();
                    let subtitle = format!(
                        "{} · {} · {}",
                        acc.path,
                        acc.plan.label(),
                        describe_live_data(&acc.path)
                    );

                    Frame::NONE
                        .fill(egui::Color32::from_rgb(36, 36, 42))
                        .corner_radius(CornerRadius::same(8))
                        .stroke(Stroke::new(1.0_f32, egui::Color32::from_rgb(56, 56, 64)))
                        .inner_margin(Margin::symmetric(10, 8))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    ui.label(RichText::new(&title).size(13.0).strong().color(TEXT_PRIMARY));
                                    ui.label(RichText::new(&subtitle).size(11.0).color(TEXT_MUTED));
                                });
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    let can_remove = count > 1;
                                    if ui
                                        .add_enabled(can_remove, egui::Button::new("Remove"))
                                        .on_hover_text(if can_remove {
                                            "Stop tracking this folder"
                                        } else {
                                            "At least one folder is needed"
                                        })
                                        .clicked()
                                    {
                                        remove_idx = Some(idx);
                                    }
                                    if ui
                                        .add_enabled(idx > 0, egui::Button::new("↑"))
                                        .on_hover_text("Move up (order in the panel)")
                                        .clicked()
                                    {
                                        swap_up = Some(idx);
                                    }
                                });
                            });

                            ui.add_space(4.0);
                            egui::CollapsingHeader::new(
                                RichText::new("Edit account").size(11.5).color(TEXT_SECTION),
                            )
                            .id_salt(format!("acc_edit_{idx}"))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new("Display name:")
                                            .size(12.0)
                                            .color(TEXT_MUTED),
                                    );
                                    let hint = format!("empty: {}", folder_name(&acc.path));
                                    let resp = ui.add(
                                        egui::TextEdit::singleline(&mut draft.name_drafts[idx])
                                            .hint_text(hint)
                                            .desired_width(220.0),
                                    );
                                    if ui.button("Apply").clicked()
                                        || (resp.lost_focus()
                                            && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                                    {
                                        s.config.accounts[idx].name =
                                            draft.name_drafts[idx].trim().to_string();
                                        accounts_dirty = true;
                                    }
                                });

                                ui.horizontal(|ui| {
                                    ui.label(RichText::new("Folder:").size(12.0).color(TEXT_MUTED));
                                    let resp = ui.add(
                                        egui::TextEdit::singleline(&mut draft.path_drafts[idx])
                                            .desired_width(240.0),
                                    );
                                    if ui.button("Apply").clicked()
                                        || (resp.lost_focus()
                                            && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                                    {
                                        let norm = normalize_display_path(&draft.path_drafts[idx]);
                                        if norm.is_empty() {
                                            toast_msg = Some("Enter a folder path".to_string());
                                        } else {
                                            let exp = expand_path(&norm);
                                            let duplicate = s
                                                .config
                                                .accounts
                                                .iter()
                                                .enumerate()
                                                .any(|(j, other)| {
                                                    j != idx
                                                        && paths_equal(&other.expanded_dir(), &exp)
                                                });
                                            if duplicate {
                                                toast_msg =
                                                    Some(format!("{norm} is already in the list"));
                                            } else {
                                                s.config.accounts[idx].path = norm.clone();
                                                draft.path_drafts[idx] = norm;
                                                accounts_dirty = true;
                                            }
                                        }
                                    }
                                });

                                ui.horizontal(|ui| {
                                    ui.label(RichText::new("Plan:").size(12.0).color(TEXT_MUTED));
                                    let mut current_plan = s.config.accounts[idx].plan;
                                    egui::ComboBox::from_id_salt(format!("plan_combo_{idx}"))
                                        .selected_text(current_plan.combo_label())
                                        .show_ui(ui, |ui| {
                                            for plan in Plan::ALL {
                                                ui.selectable_value(
                                                    &mut current_plan,
                                                    plan,
                                                    plan.combo_label(),
                                                );
                                            }
                                        });
                                    if current_plan != s.config.accounts[idx].plan {
                                        s.config.accounts[idx].plan = current_plan;
                                        accounts_dirty = true;
                                    }
                                });
                            });
                        });
                }

                if let Some(i) = swap_up {
                    s.config.accounts.swap(i - 1, i);
                    draft.path_drafts.swap(i - 1, i);
                    draft.name_drafts.swap(i - 1, i);
                    accounts_dirty = true;
                }
                if let Some(i) = remove_idx {
                    if s.config.accounts.len() > 1 {
                        s.config.accounts.remove(i);
                        draft.path_drafts.remove(i);
                        draft.name_drafts.remove(i);
                        accounts_dirty = true;
                    }
                }

                // Add folder row
                ui.horizontal(|ui| {
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut draft.new_folder_input)
                            .hint_text("Add folder, e.g. ~/.claude-work")
                            .desired_width(280.0),
                    );
                    let mut try_add: Option<String> = None;
                    if ui.button("Add").clicked()
                        || (resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                    {
                        try_add = Some(draft.new_folder_input.clone());
                    }
                    if ui
                        .button("Browse…")
                        .on_hover_text("Choose a Claude Code config folder")
                        .clicked()
                    {
                        if let Some(folder) = rfd::FileDialog::new()
                            .set_title("Choose a Claude Code config folder")
                            .set_directory(home_dir())
                            .pick_folder()
                        {
                            try_add = Some(folder.to_string_lossy().to_string());
                        }
                    }

                    if let Some(raw) = try_add {
                        let norm = normalize_display_path(&raw);
                        if norm.is_empty() {
                            toast_msg = Some("Enter a folder path".to_string());
                        } else {
                            let exp = expand_path(&norm);
                            let dup = s
                                .config
                                .accounts
                                .iter()
                                .any(|a| paths_equal(&a.expanded_dir(), &exp));
                            if dup {
                                toast_msg = Some(format!("{norm} is already in the list"));
                            } else {
                                s.config.accounts.push(AccountConfig {
                                    name: String::new(),
                                    path: norm.clone(),
                                    plan: Plan::Pro,
                                });
                                draft.path_drafts.push(norm);
                                draft.name_drafts.push(String::new());
                                draft.new_folder_input.clear();
                                accounts_dirty = true;
                            }
                        }
                    }
                });

                if let Some(msg) = toast_msg {
                    s.set_toast(msg);
                }

                ui.separator();

                // ── Status Line ────────────────────────────────────────────────
                ui.label(RichText::new("Status Line").size(16.0).strong().color(TEXT_PRIMARY));
                ui.label(
                    RichText::new(
                        "Pace Meter gets the limits from the Claude Code status line. \
                         In each config folder, set statusLine.command in settings.json to the command \
                         below. If you already have a status line command, append it after this one: \
                         it receives the exact same stdin and draws your status line as before.",
                    )
                    .size(12.0)
                    .color(TEXT_MUTED),
                );

                let tap_cmd = tap_command_for_settings();
                let json_escaped = tap_cmd.replace('\\', "\\\\").replace('"', "\\\"");
                let snippet = format!(
                    "\"statusLine\": {{\"type\": \"command\", \"command\": \"{json_escaped}\"}}"
                );

                Frame::NONE
                    .fill(egui::Color32::from_rgb(20, 20, 24))
                    .corner_radius(CornerRadius::same(6))
                    .stroke(Stroke::new(1.0_f32, egui::Color32::from_rgb(56, 56, 64)))
                    .inner_margin(Margin::symmetric(10, 8))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&tap_cmd)
                                        .monospace()
                                        .size(11.5)
                                        .color(TEXT_SECTION),
                                )
                                .wrap(),
                            );
                        });
                    });

                if ui
                    .button("Copy settings.json snippet")
                    .on_hover_text(&snippet)
                    .clicked()
                {
                    ctx.copy_text(snippet);
                    s.set_toast("Copied the settings.json snippet");
                }

                ui.separator();

                // ── General ────────────────────────────────────────────────────
                ui.label(RichText::new("General").size(16.0).strong().color(TEXT_PRIMARY));

                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Refresh interval (seconds):")
                            .size(12.5)
                            .color(TEXT_SECTION),
                    );
                    let mut secs = s.config.refresh_interval;
                    let resp = ui.add(
                        egui::DragValue::new(&mut secs)
                            .range(10..=600)
                            .speed(1.0)
                            .suffix(" s"),
                    );
                    if resp.changed() {
                        s.config.refresh_interval = secs;
                        config_dirty = true;
                    }
                });
                ui.label(
                    RichText::new(
                        "How often to update time-based estimates. New status line data appears immediately.",
                    )
                    .size(11.0)
                    .color(TEXT_MUTED),
                );

                let mut autostart = s.config.start_with_windows;
                if ui
                    .checkbox(&mut autostart, "Start Pace Meter automatically with Windows")
                    .changed()
                {
                    pending_autostart = Some(autostart);
                }

                ui.separator();

                // ── Panel / Mini Bar Display ───────────────────────────────────
                ui.label(RichText::new("Panel Display").size(16.0).strong().color(TEXT_PRIMARY));

                let mut show_mini = s.mini_bar_visible;
                if ui
                    .checkbox(&mut show_mini, "Show always-on-top Mini Bar")
                    .changed()
                {
                    pending_mini_bar = Some(show_mini);
                }

                ui.horizontal(|ui| {
                    ui.label(RichText::new("Display mode:").size(12.5).color(TEXT_SECTION));
                    let mut mode = s.config.display_mode;
                    egui::ComboBox::from_id_salt("display_mode_combo")
                        .selected_text(mode.label())
                        .show_ui(ui, |ui| {
                            for m in DisplayMode::ALL {
                                ui.selectable_value(&mut mode, m, m.label());
                            }
                        });
                    if mode != s.config.display_mode {
                        s.config.display_mode = mode;
                        config_dirty = true;
                    }
                });

                if ui
                    .checkbox(&mut s.config.show_icon, "Show icon in Mini Bar")
                    .changed()
                {
                    config_dirty = true;
                }

                ui.horizontal(|ui| {
                    ui.label(RichText::new("Panel icon:").size(12.5).color(TEXT_SECTION));
                    let icon_label = if s.config.panel_icon.trim().is_empty() {
                        "Built-in icon".to_string()
                    } else {
                        Path::new(&s.config.panel_icon)
                            .file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_else(|| s.config.panel_icon.clone())
                    };
                    ui.label(RichText::new(icon_label).size(12.0).color(TEXT_MUTED));

                    if ui.button("Choose image…").clicked() {
                        if let Some(file) = rfd::FileDialog::new()
                            .set_title("Choose a panel icon")
                            .add_filter("Images", &["png", "jpg", "jpeg", "ico", "bmp", "webp"])
                            .pick_file()
                        {
                            s.config.panel_icon =
                                normalize_display_path(&file.to_string_lossy());
                            config_dirty = true;
                        }
                    }

                    let has_custom = !s.config.panel_icon.trim().is_empty();
                    if ui
                        .add_enabled(has_custom, egui::Button::new("Reset"))
                        .on_hover_text("Use the built-in icon")
                        .clicked()
                    {
                        s.config.panel_icon.clear();
                        config_dirty = true;
                    }
                });
            });

            if let Some(enabled) = pending_autostart {
                s.set_start_with_windows(enabled);
            }
            if let Some(show) = pending_mini_bar {
                s.set_mini_bar_visible(show);
            }
            if accounts_dirty {
                s.save_config();
                s.rebuild_accounts();
                s.refresh_all();
            } else if config_dirty {
                s.save_config();
            }
        });

    if accounts_dirty || config_dirty || pending_mini_bar.is_some() || pending_autostart.is_some() {
        if pending_mini_bar.is_some() {
            // Briefly wake Root so the deferred Mini Bar viewport spawns/closes immediately
            ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Visible(true));
        }
        request_all_repaints(ctx);
    }
}
