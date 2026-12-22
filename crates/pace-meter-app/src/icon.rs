// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Anton Katsarov <anton@katsarov.org>

use pace_meter_core::paths::expand_path;
use pace_meter_core::{AccountSnapshot, CombinedSnapshot, UsageLevel};

pub fn usage_rgb(level: UsageLevel) -> [u8; 3] {
    match level {
        UsageLevel::Low => [0x22, 0xc5, 0x5e],      // #22c55e
        UsageLevel::Medium => [0xea, 0xb3, 0x08],   // #eab308
        UsageLevel::High => [0xf9, 0x73, 0x16],     // #f97316
        UsageLevel::Critical => [0xef, 0x44, 0x44], // #ef4444
    }
}

/// Loads a user-selected custom icon image (PNG, JPG, ICO, BMP, WEBP) as RGBA bytes.
pub fn load_custom_icon_rgba(raw_path: &str) -> Option<(Vec<u8>, u32, u32)> {
    let trimmed = raw_path.trim();
    if trimmed.is_empty() {
        return None;
    }
    let expanded = expand_path(trimmed);
    let img = image::open(&expanded).ok()?;
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    if w == 0 || h == 0 {
        return None;
    }
    Some((rgba.into_raw(), w, h))
}

/// Renders the built-in Pace Meter emblem (half 7-ray star on the left, half gauge with
/// needle on the right, matching `pace-meter-symbolic.svg`) into an RGBA buffer using
/// 2x2 supersampling for crisp edges at 16px–64px.
pub fn render_builtin_icon(size: u32, color: [u8; 3]) -> Vec<u8> {
    let mut buf = vec![0u8; (size * size * 4) as usize];
    let scale = 16.0 / (size as f32);

    // 7 rays from (6.6, 8.0) spanning 90°..270° (top, upper-left, ..., bottom)
    let rays: [(f32, f32); 7] = [
        (6.60, 2.80),
        (4.00, 3.50),
        (2.10, 5.40),
        (1.40, 8.00),
        (2.10, 10.60),
        (4.00, 12.50),
        (6.60, 13.20),
    ];

    for py in 0..size {
        for px in 0..size {
            let mut hits = 0u32;
            for sy in 0..2 {
                for sx in 0..2 {
                    let x = (px as f32 + (sx as f32 + 0.5) * 0.5) * scale;
                    let y = (py as f32 + (sy as f32 + 0.5) * 0.5) * scale;

                    let mut inside = false;

                    // Left half-hub semicircle centered at (6.6, 8.0), r = 1.6, x <= 6.6
                    let dx_l = x - 6.6;
                    let dy_l = y - 8.0;
                    if x <= 6.6 && (dx_l * dx_l + dy_l * dy_l) <= 1.6 * 1.6 {
                        inside = true;
                    }

                    // 7 rounded rays on the left half
                    if !inside {
                        for &(rx, ry) in &rays {
                            if point_to_segment_dist_sq(x, y, 6.6, 8.0, rx, ry) <= 0.62 * 0.62 {
                                inside = true;
                                break;
                            }
                        }
                    }

                    // Right half-gauge outer arc centered at (8.6, 8.0), r in [4.9, 6.3], x >= 8.6
                    if !inside && x >= 8.6 {
                        let dx_r = x - 8.6;
                        let dy_r = y - 8.0;
                        let r2 = dx_r * dx_r + dy_r * dy_r;
                        if (4.9 * 4.9..=6.3 * 6.3).contains(&r2) {
                            inside = true;
                        }
                        // Inner pivot half-circle r = 1.5
                        if r2 <= 1.5 * 1.5 {
                            inside = true;
                        }
                    }

                    // Gauge needle triangle: (9.06, 8.59), (11.99, 5.35), (8.14, 7.41)
                    if !inside
                        && point_in_triangle(x, y, (9.06, 8.59), (11.99, 5.35), (8.14, 7.41))
                    {
                        inside = true;
                    }

                    if inside {
                        hits += 1;
                    }
                }
            }

            if hits > 0 {
                let idx = ((py * size + px) * 4) as usize;
                buf[idx] = color[0];
                buf[idx + 1] = color[1];
                buf[idx + 2] = color[2];
                buf[idx + 3] = ((hits * 255) / 4) as u8;
            }
        }
    }

    buf
}

/// Renders a crisp 32x32 dynamic Windows 10 system tray icon showing:
/// - Dark rounded container (readable on both light and dark taskbars)
/// - Top bar: 5-hour usage (if present)
/// - Bottom bar: 7-day usage (or combined weighted 7-day when 2+ accounts) + blue "now" marker
/// - Falls back to the built-in emblem when no live data has arrived yet.
pub fn render_tray_icon(
    accounts: &[AccountSnapshot],
    combined: Option<&CombinedSnapshot>,
    size: u32,
) -> Vec<u8> {
    let primary = accounts.first();
    let has_any_data = accounts.iter().any(|a| a.has_usage);

    let mut buf = vec![0u8; (size * size * 4) as usize];

    // Background rounded square pill (#1c1c21) with subtle light border
    let radius = (size as f32) * 0.22;
    let margin = 1.0_f32;
    let s = size as f32;
    for y in 0..size {
        for x in 0..size {
            let fx = x as f32 + 0.5;
            let fy = y as f32 + 0.5;
            let d = rounded_box_sdf(fx - s * 0.5, fy - s * 0.5, s * 0.5 - margin, s * 0.5 - margin, radius);
            if d <= 0.0 {
                let is_border = d > -1.2;
                let col = if is_border {
                    [72u8, 72, 82, 230]
                } else {
                    [28u8, 28, 33, 245]
                };
                put_pixel(&mut buf, size, x, y, col);
            }
        }
    }

    if !has_any_data {
        // Composite the built-in emblem centered inside the pill
        let emblem = render_builtin_icon(size, [215, 215, 222]);
        for i in (0..buf.len()).step_by(4) {
            let a = emblem[i + 3] as f32 / 255.0;
            if a > 0.0 {
                for c in 0..3 {
                    let dst = buf[i + c] as f32;
                    let src = emblem[i + c] as f32;
                    buf[i + c] = (src * a + dst * (1.0 - a)).round().clamp(0.0, 255.0) as u8;
                }
            }
        }
        return buf;
    }

    let five_meter = primary.and_then(|a| a.five_hour.as_ref());
    let seven_meter = combined
        .map(|c| &c.meter)
        .or_else(|| primary.and_then(|a| a.seven_day.as_ref()));
    let stale = primary.map(|a| a.stale).unwrap_or(false);

    let pad_x = (size as f32 * 0.14).round() as i32;
    let bar_w = (size as i32 - pad_x * 2).max(4);
    let bar_h = (size as f32 * 0.22).round().max(4.0) as i32;

    match (five_meter, seven_meter) {
        (Some(five), Some(seven)) => {
            let y1 = (size as f32 * 0.22).round() as i32;
            let y2 = (size as f32 * 0.58).round() as i32;
            draw_bar(&mut buf, size, pad_x, y1, bar_w, bar_h, five.usage, five.level, stale, None);
            draw_bar(
                &mut buf,
                size,
                pad_x,
                y2,
                bar_w,
                bar_h,
                seven.usage,
                seven.level,
                stale,
                seven.elapsed,
            );
        }
        (Some(only), None) => {
            let y = ((size as i32) - bar_h) / 2;
            draw_bar(&mut buf, size, pad_x, y, bar_w, bar_h, only.usage, only.level, stale, None);
        }
        (None, Some(only)) => {
            let y = ((size as i32) - bar_h) / 2;
            draw_bar(
                &mut buf,
                size,
                pad_x,
                y,
                bar_w,
                bar_h,
                only.usage,
                only.level,
                stale,
                only.elapsed,
            );
        }
        (None, None) => {}
    }

    buf
}

#[allow(clippy::too_many_arguments)]
fn draw_bar(
    buf: &mut [u8],
    size: u32,
    x0: i32,
    y0: i32,
    w: i32,
    h: i32,
    usage: f64,
    level: UsageLevel,
    stale: bool,
    elapsed: Option<f64>,
) {
    // Track background
    fill_rect(buf, size, x0, y0, w, h, [70, 70, 80, 255]);

    // Filled bar
    let pct = (usage.clamp(0.0, 100.0) / 100.0) as f32;
    let fill_w = (w as f32 * pct).round() as i32;
    if fill_w > 0 {
        let mut rgb = usage_rgb(level);
        if stale {
            rgb = [rgb[0] / 2, rgb[1] / 2, rgb[2] / 2];
        }
        fill_rect(buf, size, x0, y0, fill_w, h, [rgb[0], rgb[1], rgb[2], 255]);
    }

    // Blue "now" marker (#60a5fa), protruding 2px above & below the weekly bar
    if let Some(el) = elapsed {
        let marker_w = 2;
        let mx = x0 + ((w as f32 * (el.clamp(0.0, 1.0) as f32)).round() as i32 - 1)
            .clamp(0, (w - marker_w).max(0));
        let col = if stale {
            [0x40, 0x68, 0x9c, 255]
        } else {
            [0x60, 0xa5, 0xfa, 255]
        };
        fill_rect(buf, size, mx, y0 - 2, marker_w, h + 4, col);
    }
}

fn fill_rect(buf: &mut [u8], size: u32, x0: i32, y0: i32, w: i32, h: i32, col: [u8; 4]) {
    let max = size as i32;
    for y in y0.max(0)..(y0 + h).min(max) {
        for x in x0.max(0)..(x0 + w).min(max) {
            put_pixel(buf, size, x as u32, y as u32, col);
        }
    }
}

fn put_pixel(buf: &mut [u8], size: u32, x: u32, y: u32, col: [u8; 4]) {
    if x >= size || y >= size {
        return;
    }
    let idx = ((y * size + x) * 4) as usize;
    buf[idx] = col[0];
    buf[idx + 1] = col[1];
    buf[idx + 2] = col[2];
    buf[idx + 3] = col[3];
}

fn rounded_box_sdf(px: f32, py: f32, bx: f32, by: f32, r: f32) -> f32 {
    let qx = px.abs() - bx + r;
    let qy = py.abs() - by + r;
    let out_dist = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
    let in_dist = qx.max(qy).min(0.0);
    out_dist + in_dist - r
}

fn point_to_segment_dist_sq(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let abx = bx - ax;
    let aby = by - ay;
    let apx = px - ax;
    let apy = py - ay;
    let len_sq = abx * abx + aby * aby;
    let t = if len_sq > 0.0 {
        ((apx * abx + apy * aby) / len_sq).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let cx = ax + t * abx;
    let cy = ay + t * aby;
    let dx = px - cx;
    let dy = py - cy;
    dx * dx + dy * dy
}

fn point_in_triangle(
    px: f32,
    py: f32,
    a: (f32, f32),
    b: (f32, f32),
    c: (f32, f32),
) -> bool {
    let d1 = sign(px, py, a.0, a.1, b.0, b.1);
    let d2 = sign(px, py, b.0, b.1, c.0, c.1);
    let d3 = sign(px, py, c.0, c.1, a.0, a.1);
    let has_neg = d1 < 0.0 || d2 < 0.0 || d3 < 0.0;
    let has_pos = d1 > 0.0 || d2 > 0.0 || d3 > 0.0;
    !(has_neg && has_pos)
}

fn sign(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    (px - bx) * (ay - by) - (ax - bx) * (py - by)
}
