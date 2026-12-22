// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Baptiste-Pasquier (original "Claude Code Usage" extension, MIT)
// SPDX-FileCopyrightText: 2026 Anton Katsarov <anton@katsarov.org>

use eframe::egui::{self, Color32, CornerRadius, Rect, RichText, Sense, Vec2};
use pace_meter_core::pace::clamp_percent;
use pace_meter_core::{AccountSnapshot, MeterView, PaceStatus, UsageLevel};

pub const BG_CARD: Color32 = Color32::from_rgb(28, 28, 32);
pub const BG_BORDER: Color32 = Color32::from_rgba_premultiplied(64, 64, 72, 230);
pub const BG_MINI: Color32 = Color32::from_rgb(24, 24, 28);
pub const TEXT_PRIMARY: Color32 = Color32::WHITE;
pub const TEXT_SECTION: Color32 = Color32::from_rgb(0xe0, 0xe0, 0xe0);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(0xa0, 0xa0, 0xa0);
pub const COLOR_WARNING: Color32 = Color32::from_rgb(0xf9, 0x73, 0x16);
pub const COLOR_UNDER: Color32 = Color32::from_rgb(0x22, 0xc5, 0x5e);
pub const COLOR_NOW_PANEL: Color32 = Color32::from_rgb(0x60, 0xa5, 0xfa);

pub const PANEL_BAR_WIDTH: f32 = 40.0;
pub const PANEL_BAR_HEIGHT: f32 = 4.0;

pub fn usage_color(level: UsageLevel) -> Color32 {
    match level {
        UsageLevel::Low => Color32::from_rgb(0x22, 0xc5, 0x5e),
        UsageLevel::Medium => Color32::from_rgb(0xea, 0xb3, 0x08),
        UsageLevel::High => Color32::from_rgb(0xf9, 0x73, 0x16),
        UsageLevel::Critical => Color32::from_rgb(0xef, 0x44, 0x44),
    }
}

pub fn pace_color(status: PaceStatus) -> Color32 {
    match status {
        PaceStatus::Over => COLOR_WARNING,
        PaceStatus::Under => COLOR_UNDER,
        PaceStatus::Even => TEXT_MUTED,
    }
}

/// Applies the dark GNOME-inspired visual palette to an egui `Context`.
pub fn apply_dark_theme(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.window_fill = BG_CARD;
    visuals.panel_fill = BG_CARD;
    visuals.override_text_color = Some(TEXT_SECTION);
    visuals.widgets.noninteractive.bg_fill = Color32::from_rgb(36, 36, 42);
    visuals.widgets.inactive.bg_fill = Color32::from_rgb(44, 44, 52);
    visuals.widgets.hovered.bg_fill = Color32::from_rgb(58, 58, 68);
    visuals.widgets.active.bg_fill = Color32::from_rgb(72, 72, 84);
    ctx.set_visuals(visuals);
}

/// Draws a full UsageMeter section in the flyout (mirrors `UsageMeter` in `extension.js`):
/// - Title + right-aligned `XX.X%`
/// - 8px progress bar colored by usage level + 6 day-divider ticks + 12px white "now" marker
/// - Optional pace row (`Now: day 4 of 7 (51%)` | `5% over pace`)
/// - Optional note line (`Idle 8h 25m → on pace at 21:30` or 5-hour forecast)
/// - Optional reset time (`Resets: 28.12 14:00`)
pub fn draw_usage_meter(ui: &mut egui::Ui, meter: &MeterView) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 4.0;

        // Header row: title left, percentage right
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(&meter.title)
                    .size(13.0)
                    .strong()
                    .color(TEXT_SECTION),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(format!("{:.1}%", meter.usage))
                        .size(13.0)
                        .strong()
                        .color(TEXT_PRIMARY),
                );
            });
        });

        // Progress bar area (allocate 12px tall so the 12px "now" marker fits cleanly centered)
        let desired_w = ui.available_width().max(180.0);
        let (outer_rect, _) = ui.allocate_exact_size(Vec2::new(desired_w, 12.0), Sense::hover());
        let bar_rect = Rect::from_min_size(
            egui::pos2(outer_rect.min.x, outer_rect.min.y + 2.0),
            Vec2::new(outer_rect.width(), 8.0),
        );

        let painter = ui.painter();

        // Track background: rgba(255, 255, 255, 0.1)
        painter.rect_filled(
            bar_rect,
            CornerRadius::same(4),
            Color32::from_rgba_unmultiplied(255, 255, 255, 26),
        );

        // Filled bar
        let frac = (clamp_percent(meter.usage) / 100.0) as f32;
        if frac > 0.0 {
            let fill_w = (bar_rect.width() * frac).round().max(1.0);
            let fill_rect = Rect::from_min_size(bar_rect.min, Vec2::new(fill_w, bar_rect.height()));
            painter.rect_filled(fill_rect, CornerRadius::same(4), usage_color(meter.level));
        }

        // Day boundary ticks (6 vertical dark cuts at 1/7 .. 6/7) + white "now" marker
        if let Some(elapsed) = meter.elapsed {
            let tick_color = Color32::from_rgba_unmultiplied(0, 0, 0, 140);
            for day in 1..7 {
                let x = bar_rect.min.x + ((day as f32 / 7.0) * bar_rect.width()).round();
                let tick_rect = Rect::from_min_size(
                    egui::pos2(x, bar_rect.min.y),
                    Vec2::new(1.0, bar_rect.height()),
                );
                painter.rect_filled(tick_rect, CornerRadius::ZERO, tick_color);
            }

            // White "now" marker: 2px wide, 12px tall, clamped inside bar width
            let marker_w = 2.0;
            let raw_x = (elapsed.clamp(0.0, 1.0) as f32) * bar_rect.width() - marker_w * 0.5;
            let mx = bar_rect.min.x + raw_x.round().clamp(0.0, (bar_rect.width() - marker_w).max(0.0));
            let marker_rect = Rect::from_min_size(
                egui::pos2(mx, outer_rect.min.y),
                Vec2::new(marker_w, 12.0),
            );
            painter.rect_filled(marker_rect, CornerRadius::same(1), Color32::WHITE);
        }

        // Pace row: "Now: day X of 7 (YY%)" | "Z% over/under/on pace"
        if meter.elapsed.is_some() {
            ui.horizontal(|ui| {
                if let Some(now_text) = &meter.now_text {
                    ui.label(RichText::new(now_text).size(11.0).color(TEXT_MUTED));
                }
                if let (Some(pace_text), Some(status)) = (&meter.pace_text, meter.pace_status) {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new(pace_text)
                                .size(11.0)
                                .strong()
                                .color(pace_color(status)),
                        );
                    });
                }
            });
        }

        // Optional note ("Idle ... → on pace" or 5-hour forecast)
        if let Some(note) = &meter.note {
            let col = if meter.note_warning {
                COLOR_WARNING
            } else {
                TEXT_MUTED
            };
            ui.label(RichText::new(note).size(11.0).color(col));
        }

        // Optional reset timestamp
        if let Some(reset_text) = &meter.reset_text {
            ui.label(RichText::new(reset_text).size(11.0).color(TEXT_MUTED));
        }
    });
}

/// Draws the compact dual mini progress bars used in the Always-On-Top Mini Bar
/// (mirrors `.claude-panel-bars-box` / `.claude-panel-progress-*` in `stylesheet.css`):
/// 40px wide, 4px tall per bar, 2px vertical gap, white fill (50% alpha when stale),
/// and 2x6px blue `#60a5fa` "now" marker on the weekly bar.
pub fn draw_panel_dual_bars(ui: &mut egui::Ui, account: &AccountSnapshot) {
    let show_five = account.five_hour.is_some();
    let show_seven = account.seven_day.is_some() || !account.has_usage;
    let bar_count = (show_five as usize) + (show_seven as usize);
    if bar_count == 0 {
        return;
    }

    let total_h = if bar_count == 2 {
        PANEL_BAR_HEIGHT * 2.0 + 4.0 // 2px gap + 1px top/bottom headroom for 6px marker
    } else {
        PANEL_BAR_HEIGHT + 2.0
    };

    let (rect, _) = ui.allocate_exact_size(Vec2::new(PANEL_BAR_WIDTH, total_h), Sense::hover());
    let painter = ui.painter();

    let track_col = Color32::from_rgba_unmultiplied(255, 255, 255, 51);
    let fill_col = if account.stale {
        Color32::from_rgba_unmultiplied(255, 255, 255, 128)
    } else {
        Color32::WHITE
    };
    let marker_col = if account.stale {
        Color32::from_rgba_unmultiplied(0x60, 0xa5, 0xfa, 128)
    } else {
        COLOR_NOW_PANEL
    };

    let mut y = rect.min.y + 1.0;

    if let Some(five) = &account.five_hour {
        let bg = Rect::from_min_size(egui::pos2(rect.min.x, y), Vec2::new(PANEL_BAR_WIDTH, PANEL_BAR_HEIGHT));
        painter.rect_filled(bg, CornerRadius::same(2), track_col);
        let fill_w = ((clamp_percent(five.usage) / 100.0) as f32 * PANEL_BAR_WIDTH).round();
        if fill_w > 0.0 {
            painter.rect_filled(
                Rect::from_min_size(bg.min, Vec2::new(fill_w, PANEL_BAR_HEIGHT)),
                CornerRadius::same(2),
                fill_col,
            );
        }
        y += PANEL_BAR_HEIGHT + 2.0;
    }

    if show_seven {
        let bg = Rect::from_min_size(egui::pos2(rect.min.x, y), Vec2::new(PANEL_BAR_WIDTH, PANEL_BAR_HEIGHT));
        painter.rect_filled(bg, CornerRadius::same(2), track_col);
        if let Some(seven) = &account.seven_day {
            let fill_w = ((clamp_percent(seven.usage) / 100.0) as f32 * PANEL_BAR_WIDTH).round();
            if fill_w > 0.0 {
                painter.rect_filled(
                    Rect::from_min_size(bg.min, Vec2::new(fill_w, PANEL_BAR_HEIGHT)),
                    CornerRadius::same(2),
                    fill_col,
                );
            }
            if let Some(elapsed) = seven.elapsed {
                let marker_w = 2.0;
                let raw_x = (elapsed.clamp(0.0, 1.0) as f32) * PANEL_BAR_WIDTH - marker_w * 0.5;
                let mx = bg.min.x + raw_x.round().clamp(0.0, PANEL_BAR_WIDTH - marker_w);
                let marker_rect = Rect::from_min_size(
                    egui::pos2(mx, bg.min.y - 1.0),
                    Vec2::new(marker_w, PANEL_BAR_HEIGHT + 2.0),
                );
                painter.rect_filled(marker_rect, CornerRadius::same(1), marker_col);
            }
        }
    }
}
