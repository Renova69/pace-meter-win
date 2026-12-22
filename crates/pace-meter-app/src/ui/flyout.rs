// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Baptiste-Pasquier (original "Claude Code Usage" extension, MIT)
// SPDX-FileCopyrightText: 2026 Anton Katsarov <anton@katsarov.org>

use crate::ui::meters::{
    draw_usage_meter, BG_BORDER, BG_CARD, COLOR_WARNING, TEXT_MUTED, TEXT_PRIMARY, TEXT_SECTION,
};
use crate::watcher::SharedState;
use eframe::egui::{self, CornerRadius, Frame, Margin, RichText, Stroke};

pub const FLYOUT_WIDTH: f32 = 316.0;
pub const FLYOUT_MIN_HEIGHT: f32 = 160.0;
pub const FLYOUT_MAX_HEIGHT: f32 = 680.0;

pub struct FlyoutActions {
    pub open_settings: bool,
    pub refresh: bool,
    pub toggle_mini_bar: bool,
    pub hide_flyout: bool,
    pub desired_height: f32,
}

/// Renders the borderless dark flyout card mirroring the GNOME Shell PopupMenu.
pub fn draw_flyout(ctx: &egui::Context, state: &mut SharedState) -> FlyoutActions {
    let mut actions = FlyoutActions {
        open_settings: false,
        refresh: false,
        toggle_mini_bar: false,
        hide_flyout: false,
        desired_height: FLYOUT_MIN_HEIGHT,
    };

    let card_frame = Frame::NONE
        .fill(BG_CARD)
        .corner_radius(CornerRadius::same(10))
        .stroke(Stroke::new(1.0_f32, BG_BORDER))
        .inner_margin(Margin::symmetric(14, 12));

    egui::CentralPanel::default()
        .frame(Frame::NONE)
        .show(ctx, |ui| {
            let response = card_frame.show(ui, |ui| {
                ui.set_min_width(FLYOUT_WIDTH - 28.0);
                ui.spacing_mut().item_spacing.y = 8.0;

                egui::ScrollArea::vertical()
                    .max_height(FLYOUT_MAX_HEIGHT - 64.0)
                    .show(ui, |ui| {
                        for (idx, acc) in state.snapshots.iter().enumerate() {
                            if idx > 0 {
                                ui.add_space(2.0);
                                ui.separator();
                                ui.add_space(2.0);
                            }

                            // Account header: Name left, Plan right
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(&acc.name)
                                        .size(14.0)
                                        .strong()
                                        .color(TEXT_PRIMARY),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.label(
                                            RichText::new(&acc.plan_label)
                                                .size(11.0)
                                                .color(TEXT_MUTED),
                                        );
                                    },
                                );
                            });

                            if let Some(five) = &acc.five_hour {
                                draw_usage_meter(ui, five);
                            }
                            if let Some(seven) = &acc.seven_day {
                                draw_usage_meter(ui, seven);
                            }

                            if let Some(status) = &acc.status_text {
                                ui.label(RichText::new(status).size(11.0).color(COLOR_WARNING));
                            }
                            if let Some(updated) = &acc.updated_text {
                                ui.label(RichText::new(updated).size(11.0).color(TEXT_MUTED));
                            }
                        }

                        if let Some(combined) = &state.combined {
                            ui.add_space(2.0);
                            ui.separator();
                            ui.add_space(2.0);

                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new("Combined")
                                        .size(14.0)
                                        .strong()
                                        .color(TEXT_PRIMARY),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.label(
                                            RichText::new(&combined.weights_label)
                                                .size(11.0)
                                                .color(TEXT_MUTED),
                                        );
                                    },
                                );
                            });
                            draw_usage_meter(ui, &combined.meter);
                        }
                    });

                ui.separator();

                // Bottom action bar: Settings | Mini Bar toggle | Refresh
                ui.horizontal(|ui| {
                    let settings_btn = egui::Button::new(
                        RichText::new("Settings").size(12.0).color(TEXT_SECTION),
                    )
                    .frame(false);
                    if ui.add(settings_btn).clicked() {
                        actions.open_settings = true;
                    }

                    ui.add_space(8.0);

                    let mini_label = if state.mini_bar_visible {
                        "Hide Mini Bar"
                    } else {
                        "Show Mini Bar"
                    };
                    let mini_btn = egui::Button::new(
                        RichText::new(mini_label).size(12.0).color(TEXT_MUTED),
                    )
                    .frame(false);
                    if ui.add(mini_btn).clicked() {
                        actions.toggle_mini_bar = true;
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let refresh_btn = egui::Button::new(
                            RichText::new("↻").size(14.0).color(TEXT_MUTED),
                        )
                        .frame(false);
                        if ui
                            .add(refresh_btn)
                            .on_hover_text("Refresh now")
                            .clicked()
                        {
                            actions.refresh = true;
                        }
                    });
                });
            });

            actions.desired_height = response
                .response
                .rect
                .height()
                .clamp(FLYOUT_MIN_HEIGHT, FLYOUT_MAX_HEIGHT);
        });

    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        actions.hide_flyout = true;
    }

    actions
}
