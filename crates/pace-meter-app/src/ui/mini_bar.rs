// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Baptiste-Pasquier (original "Claude Code Usage" extension, MIT)
// SPDX-FileCopyrightText: 2026 Anton Katsarov <anton@katsarov.org>

use crate::icon::{load_custom_icon_rgba, render_builtin_icon};
use crate::ui::meters::{
    draw_panel_dual_bars, BG_BORDER, BG_MINI, TEXT_PRIMARY,
};
use crate::watcher::{request_all_repaints, SharedState};
use eframe::egui::{self, Color32, ColorImage, CornerRadius, Frame, Margin, RichText, Sense, Stroke, Vec2};
use pace_meter_core::DisplayMode;
use std::sync::{Arc, Mutex};
use std::time::Instant;

pub const MINI_BAR_HEIGHT: f32 = 28.0;

#[derive(Default)]
pub struct MiniBarIconCache {
    loaded_path: Option<String>,
    texture: Option<egui::TextureHandle>,
}

impl MiniBarIconCache {
    fn get_or_load(&mut self, ctx: &egui::Context, custom_path: &str) -> egui::TextureHandle {
        let needs_reload = match &self.loaded_path {
            Some(prev) => prev != custom_path || self.texture.is_none(),
            None => true,
        };
        if needs_reload {
            let color_image = if let Some((rgba, w, h)) = load_custom_icon_rgba(custom_path) {
                ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba)
            } else {
                let size = 32;
                let rgba = render_builtin_icon(size, [0xbe, 0xbe, 0xbe]);
                ColorImage::from_rgba_unmultiplied([size as usize, size as usize], &rgba)
            };
            self.texture = Some(ctx.load_texture(
                "pace_meter_mini_bar_icon",
                color_image,
                egui::TextureOptions::LINEAR,
            ));
            self.loaded_path = Some(custom_path.to_string());
        }
        self.texture.clone().unwrap()
    }
}

/// Renders the optional always-on-top frameless Mini Bar (mirrors the GNOME top panel strip):
/// - Optional built-in/custom icon
/// - Per-account dual 40px bars and/or `24%/61%` text according to `display_mode`
/// - Drag anywhere to move (auto-saves position to config.json)
/// - Left-click toggles the Flyout Popup anchored right next to the Mini Bar
/// - Right-click opens Settings
pub fn draw_mini_bar_viewport(
    ctx: &egui::Context,
    shared: &Arc<Mutex<SharedState>>,
    icon_cache: &Arc<Mutex<MiniBarIconCache>>,
) {
    let (visible, quit, show_icon, panel_icon, display_mode, snapshots) = {
        let s = shared.lock().unwrap();
        (
            s.mini_bar_visible,
            s.quit_requested,
            s.config.show_icon,
            s.config.panel_icon.clone(),
            s.config.display_mode,
            s.snapshots.clone(),
        )
    };

    if !visible || quit || ctx.input(|i| i.viewport().close_requested()) {
        if ctx.input(|i| i.viewport().close_requested()) {
            let mut s = shared.lock().unwrap();
            s.set_mini_bar_visible(false);
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        return;
    }

    let tex = if show_icon {
        let mut cache = icon_cache.lock().unwrap();
        Some(cache.get_or_load(ctx, &panel_icon))
    } else {
        None
    };

    let pill_frame = Frame::NONE
        .fill(BG_MINI)
        .corner_radius(CornerRadius::same(7))
        .stroke(Stroke::new(1.0_f32, BG_BORDER))
        .inner_margin(Margin::symmetric(8, 4));

    let mut content_width = 110.0_f32;
    let mut left_clicked = false;
    let mut right_clicked = false;
    let mut drag_started = false;

    egui::CentralPanel::default()
        .frame(Frame::NONE)
        .show(ctx, |ui| {
            let inner = pill_frame.show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;

                    if let Some(t) = &tex {
                        ui.add(egui::Image::new((t.id(), Vec2::new(16.0, 16.0))));
                    }

                    for (idx, acc) in snapshots.iter().enumerate() {
                        if idx > 0 {
                            ui.add_space(4.0);
                        }
                        if display_mode != DisplayMode::Text {
                            draw_panel_dual_bars(ui, acc);
                        }
                        if display_mode != DisplayMode::Bar {
                            let col = if acc.stale {
                                Color32::from_rgba_unmultiplied(255, 255, 255, 128)
                            } else {
                                TEXT_PRIMARY
                            };
                            ui.label(
                                RichText::new(&acc.panel_text)
                                    .size(12.0)
                                    .strong()
                                    .color(col),
                            );
                        }
                    }
                });
            });

            content_width = inner.response.rect.width().max(64.0);

            // Overlay an interactive sense over the entire mini bar for click & native window drag
            let bar_resp = ui.interact(
                inner.response.rect,
                egui::Id::new("pace_meter_mini_bar_interact"),
                Sense::click_and_drag(),
            );

            if bar_resp.drag_started_by(egui::PointerButton::Primary) {
                drag_started = true;
            } else if bar_resp.clicked_by(egui::PointerButton::Primary) {
                left_clicked = true;
            } else if bar_resp.clicked_by(egui::PointerButton::Secondary) {
                right_clicked = true;
            }

            bar_resp.on_hover_text("Click to open Pace Meter · Drag to move · Right-click for Settings");
        });

    // Resize viewport snugly around its content
    ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(Vec2::new(
        content_width.ceil(),
        MINI_BAR_HEIGHT,
    )));

    // Persist dragged position into config
    if let Some(outer) = ctx.input(|i| i.viewport().outer_rect) {
        let pos = [outer.min.x, outer.min.y];
        let mut s = shared.lock().unwrap();
        let changed = match s.config.mini_bar_pos {
            Some(prev) => (prev[0] - pos[0]).abs() > 2.0 || (prev[1] - pos[1]).abs() > 2.0,
            None => true,
        };
        if changed && !ctx.input(|i| i.pointer.primary_down()) {
            s.config.mini_bar_pos = Some(pos);
            let _ = s.config.save();
        }
    }

    if drag_started {
        ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
    }

    if left_clicked {
        let anchor = ctx
            .input(|i| i.viewport().outer_rect)
            .map(|r| [r.center().x, r.min.y]);
        let show = {
            let mut s = shared.lock().unwrap();
            let next = !s.flyout_visible;
            s.flyout_visible = next;
            if next {
                s.flyout_anchor = anchor;
                s.flyout_needs_reposition = true;
                s.flyout_opened_at = Some(Instant::now());
                s.refresh_all();
            }
            next
        };
        ctx.send_viewport_cmd_to(
            egui::ViewportId::ROOT,
            egui::ViewportCommand::Visible(show),
        );
        if show {
            ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Focus);
        }
        request_all_repaints(ctx);
    }

    if right_clicked {
        {
            let mut s = shared.lock().unwrap();
            s.settings_open = true;
        }
        ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Visible(true));
        request_all_repaints(ctx);
    }
}
