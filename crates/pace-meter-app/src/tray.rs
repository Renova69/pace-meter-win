// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Anton Katsarov <anton@katsarov.org>

use crate::watcher::SharedState;
use eframe::egui;
use std::sync::{mpsc, Arc, Mutex};

#[derive(Debug, Clone)]
#[cfg_attr(not(windows), allow(dead_code))]
pub struct TrayUpdate {
    pub rgba: Vec<u8>,
    pub size: u32,
    pub tooltip: String,
    pub mini_bar_checked: bool,
    pub autostart_checked: bool,
}

#[derive(Clone)]
pub struct TrayHandle {
    tx: mpsc::Sender<TrayUpdate>,
}

impl TrayHandle {
    pub fn send(&self, update: TrayUpdate) {
        let _ = self.tx.send(update);
    }
}

/// Returns the primary Windows monitor work area (excluding taskbar) in logical egui points:
/// `[left, top, right, bottom]`.
#[cfg(windows)]
pub fn work_area_logical(pixels_per_point: f32) -> Option<[f32; 4]> {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETWORKAREA};

    let scale = if pixels_per_point > 0.0 {
        pixels_per_point
    } else {
        1.0
    };
    unsafe {
        let mut rect: RECT = std::mem::zeroed();
        let ok = SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            &mut rect as *mut RECT as *mut _,
            0,
        );
        if ok != 0 {
            return Some([
                rect.left as f32 / scale,
                rect.top as f32 / scale,
                rect.right as f32 / scale,
                rect.bottom as f32 / scale,
            ]);
        }
    }
    None
}

#[cfg(not(windows))]
pub fn work_area_logical(_pixels_per_point: f32) -> Option<[f32; 4]> {
    None
}

/// Spawns a dedicated Windows system tray thread with its own Win32 message pump.
///
/// Running `tray-icon` on its own Win32 message-pump thread guarantees that:
/// 1. The tray icon bitmap & tooltip stay updated in real time even when every
///    egui window (flyout, mini bar, settings) is hidden (`Visible(false)`).
/// 2. Left-clicking the tray icon or picking a right-click menu item wakes the
///    egui root viewport immediately with zero idle CPU spin.
#[cfg(windows)]
pub fn spawn_tray(state: Arc<Mutex<SharedState>>, ctx: egui::Context) -> TrayHandle {
    use crate::watcher::request_all_repaints;
    use std::thread;
    use std::time::{Duration, Instant};
    use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
    use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, PeekMessageW, TranslateMessage, MSG, PM_REMOVE,
    };

    let (tx, rx) = mpsc::channel::<TrayUpdate>();
    let initial = state.lock().unwrap().build_tray_update();

    let _ = thread::Builder::new()
        .name("pace-meter-tray".to_string())
        .spawn(move || {
            let menu = Menu::new();
            let toggle_flyout_item = MenuItem::new("Show / Hide Pace Meter", true, None);
            let mini_bar_item =
                CheckMenuItem::new("Show Mini Bar", true, initial.mini_bar_checked, None);
            let sep1 = PredefinedMenuItem::separator();
            let refresh_item = MenuItem::new("Refresh Now", true, None);
            let settings_item = MenuItem::new("Settings…", true, None);
            let autostart_item = CheckMenuItem::new(
                "Start with Windows",
                true,
                initial.autostart_checked,
                None,
            );
            let sep2 = PredefinedMenuItem::separator();
            let quit_item = MenuItem::new("Quit", true, None);

            let _ = menu.append(&toggle_flyout_item);
            let _ = menu.append(&mini_bar_item);
            let _ = menu.append(&sep1);
            let _ = menu.append(&refresh_item);
            let _ = menu.append(&settings_item);
            let _ = menu.append(&autostart_item);
            let _ = menu.append(&sep2);
            let _ = menu.append(&quit_item);

            let Ok(icon) = Icon::from_rgba(initial.rgba, initial.size, initial.size) else {
                return;
            };

            let Ok(tray_icon) = TrayIconBuilder::new()
                .with_icon(icon)
                .with_tooltip(&initial.tooltip)
                .with_menu(Box::new(menu))
                .with_menu_on_left_click(false)
                .build()
            else {
                return;
            };

            let tray_rx = TrayIconEvent::receiver();
            let menu_rx = MenuEvent::receiver();

            loop {
                // Pump Win32 messages belonging to the tray icon's hidden HWND
                unsafe {
                    let mut msg: MSG = std::mem::zeroed();
                    while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                        TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }

                // Apply latest visual/menu updates from the watcher or UI
                let mut latest_update: Option<TrayUpdate> = None;
                while let Ok(upd) = rx.try_recv() {
                    latest_update = Some(upd);
                }
                if let Some(upd) = latest_update {
                    if let Ok(new_icon) = Icon::from_rgba(upd.rgba, upd.size, upd.size) {
                        let _ = tray_icon.set_icon(Some(new_icon));
                    }
                    let _ = tray_icon.set_tooltip(Some(&upd.tooltip));
                    mini_bar_item.set_checked(upd.mini_bar_checked);
                    autostart_item.set_checked(upd.autostart_checked);
                }

                // Handle tray icon clicks
                while let Ok(event) = tray_rx.try_recv() {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        position,
                        ..
                    } = event
                    {
                        let scale = ctx.pixels_per_point().max(1.0);
                        let anchor = [position.x as f32 / scale, position.y as f32 / scale];
                        let show = {
                            let mut s = state.lock().unwrap();
                            let next = !s.flyout_visible;
                            s.flyout_visible = next;
                            if next {
                                s.flyout_anchor = Some(anchor);
                                s.flyout_needs_reposition = true;
                                s.flyout_opened_at = Some(Instant::now());
                                s.refresh_all();
                            }
                            next
                        };
                        if show {
                            ctx.send_viewport_cmd_to(
                                egui::ViewportId::ROOT,
                                egui::ViewportCommand::Visible(true),
                            );
                            ctx.send_viewport_cmd_to(
                                egui::ViewportId::ROOT,
                                egui::ViewportCommand::Focus,
                            );
                        } else {
                            ctx.send_viewport_cmd_to(
                                egui::ViewportId::ROOT,
                                egui::ViewportCommand::Visible(false),
                            );
                        }
                        request_all_repaints(&ctx);
                    }
                }

                // Handle tray right-click context menu items
                while let Ok(event) = menu_rx.try_recv() {
                    if event.id == toggle_flyout_item.id() {
                        let show = {
                            let mut s = state.lock().unwrap();
                            let next = !s.flyout_visible;
                            s.flyout_visible = next;
                            if next {
                                s.flyout_anchor = None;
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
                            ctx.send_viewport_cmd_to(
                                egui::ViewportId::ROOT,
                                egui::ViewportCommand::Focus,
                            );
                        }
                        request_all_repaints(&ctx);
                    } else if event.id == mini_bar_item.id() {
                        let checked = mini_bar_item.is_checked();
                        {
                            let mut s = state.lock().unwrap();
                            s.set_mini_bar_visible(checked);
                        }
                        // Briefly wake Root so it spawns/closes the deferred mini bar viewport
                        ctx.send_viewport_cmd_to(
                            egui::ViewportId::ROOT,
                            egui::ViewportCommand::Visible(true),
                        );
                        request_all_repaints(&ctx);
                    } else if event.id == refresh_item.id() {
                        {
                            let mut s = state.lock().unwrap();
                            s.refresh_all();
                        }
                        request_all_repaints(&ctx);
                    } else if event.id == settings_item.id() {
                        {
                            let mut s = state.lock().unwrap();
                            s.settings_open = true;
                        }
                        ctx.send_viewport_cmd_to(
                            egui::ViewportId::ROOT,
                            egui::ViewportCommand::Visible(true),
                        );
                        request_all_repaints(&ctx);
                    } else if event.id == autostart_item.id() {
                        let checked = autostart_item.is_checked();
                        let actual = {
                            let mut s = state.lock().unwrap();
                            s.set_start_with_windows(checked);
                            s.config.start_with_windows
                        };
                        autostart_item.set_checked(actual);
                        request_all_repaints(&ctx);
                    } else if event.id == quit_item.id() {
                        {
                            let mut s = state.lock().unwrap();
                            s.quit_requested = true;
                        }
                        ctx.send_viewport_cmd_to(
                            egui::ViewportId::ROOT,
                            egui::ViewportCommand::Visible(true),
                        );
                        ctx.send_viewport_cmd_to(
                            egui::ViewportId::ROOT,
                            egui::ViewportCommand::Close,
                        );
                        request_all_repaints(&ctx);
                        return;
                    }
                }

                if state.lock().unwrap().quit_requested {
                    return;
                }

                thread::sleep(Duration::from_millis(25));
            }
        });

    TrayHandle { tx }
}

#[cfg(not(windows))]
pub fn spawn_tray(_state: Arc<Mutex<SharedState>>, _ctx: egui::Context) -> TrayHandle {
    let (tx, _rx) = mpsc::channel::<TrayUpdate>();
    TrayHandle { tx }
}
