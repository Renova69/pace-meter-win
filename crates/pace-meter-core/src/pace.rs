// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Baptiste-Pasquier (original "Claude Code Usage" extension, MIT)
// SPDX-FileCopyrightText: 2026 Anton Katsarov <anton@katsarov.org>
//
// Pace Meter for Claude Code — core pace, catch-up, and forecast calculations.

use crate::config::AccountConfig;
use crate::data::{AccountUsage, HistoryPoint, UsageWindow};
use chrono::{Local, TimeZone};

pub const STALE_AFTER_MS: i64 = 30 * 60 * 1000;
pub const WEEK_MS: i64 = 7 * 24 * 60 * 60 * 1000;
pub const PACE_TOLERANCE: f64 = 1.0;
pub const CATCH_UP_STEP_MS: i64 = 5 * 60 * 1000;
pub const FIVE_HOUR_MS: i64 = 5 * 60 * 60 * 1000;
pub const FORECAST_MIN_ELAPSED_MS: i64 = 10 * 60 * 1000;
pub const RECENT_MIN_MS: i64 = 5 * 60 * 1000;
pub const RECENT_MAX_MS: i64 = 30 * 60 * 1000;
pub const HISTORY_STEP_MS: i64 = 60 * 1000;
pub const HISTORY_MAX: usize = 40;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UsageLevel {
    Low,
    Medium,
    High,
    Critical,
}

impl UsageLevel {
    pub fn from_usage(usage: f64) -> Self {
        if usage >= 90.0 {
            UsageLevel::Critical
        } else if usage >= 70.0 {
            UsageLevel::High
        } else if usage >= 40.0 {
            UsageLevel::Medium
        } else {
            UsageLevel::Low
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaceStatus {
    Over,
    Under,
    Even,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Forecast {
    pub text: String,
    pub warning: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct WeeklyShare {
    pub name: String,
    pub weight: f64,
    pub weight_int: u32,
    pub usage: f64,
    pub resets_at_ms: i64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PacePoint {
    pub usage: f64,
    pub elapsed: f64,
}

/// Ready-to-render view model for a single UsageMeter (5-hour, 7-day, or Combined).
#[derive(Debug, Clone, PartialEq)]
pub struct MeterView {
    pub title: String,
    pub usage: f64,
    pub level: UsageLevel,
    /// Fraction of the 7-day window elapsed (`0.0..=1.0`), or `None` for 5-hour bars.
    pub elapsed: Option<f64>,
    pub now_text: Option<String>,
    pub pace_text: Option<String>,
    pub pace_status: Option<PaceStatus>,
    pub note: Option<String>,
    pub note_warning: bool,
    pub reset_text: Option<String>,
}

/// Ready-to-render view model for a single tracked account.
#[derive(Debug, Clone, PartialEq)]
pub struct AccountSnapshot {
    pub name: String,
    pub config_path: String,
    pub plan_label: String,
    pub five_hour: Option<MeterView>,
    pub seven_day: Option<MeterView>,
    /// Compact panel summary text, e.g. `"24%/61%"`, `"42%"`, `"—"`.
    pub panel_text: String,
    pub has_usage: bool,
    pub stale: bool,
    pub status_text: Option<String>,
    pub updated_text: Option<String>,
}

/// Ready-to-render view model for the Combined multi-account weekly section.
#[derive(Debug, Clone, PartialEq)]
pub struct CombinedSnapshot {
    pub weights_label: String,
    pub meter: MeterView,
}

pub fn clamp_percent(value: f64) -> f64 {
    value.clamp(0.0, 100.0)
}

/// If a window's reset timestamp has passed, the limit has cleared even without new live data.
pub fn current_window(window: Option<UsageWindow>, now_ms: i64) -> Option<UsageWindow> {
    let w = window?;
    if let Some(resets_at) = w.resets_at_ms {
        if resets_at <= now_ms {
            return Some(UsageWindow {
                utilization: 0.0,
                resets_at_ms: None,
            });
        }
    }
    Some(w)
}

/// Fraction of the 7-day window elapsed (`0.0..=1.0`), or `None` if `resets_at` is missing.
pub fn week_elapsed(window: &UsageWindow, now_ms: i64) -> Option<f64> {
    let resets_at = window.resets_at_ms?;
    let elapsed = 1.0 - (resets_at - now_ms) as f64 / WEEK_MS as f64;
    Some(elapsed.clamp(0.0, 1.0))
}

pub fn week_day_text(elapsed: f64) -> String {
    let day = ((elapsed * 7.0).floor() as i64 + 1).clamp(1, 7);
    format!("Now: day {} of 7 ({}%)", day, (elapsed * 100.0).round() as i64)
}

/// Weighted usage and elapsed week percentage at time `t_ms`, assuming zero additional usage
/// after now. Once an account passes its `resets_at`, it begins a fresh week at 0%.
pub fn pace_at(shares: &[WeeklyShare], t_ms: i64) -> PacePoint {
    let mut total = 0.0;
    let mut usage = 0.0;
    let mut elapsed = 0.0;

    for share in shares {
        let mut resets_at = share.resets_at_ms;
        let mut used = share.usage;
        if t_ms >= resets_at {
            used = 0.0;
            let weeks = ((t_ms - resets_at + 1) as f64 / WEEK_MS as f64).ceil() as i64;
            resets_at += weeks * WEEK_MS;
        }
        total += share.weight;
        usage += share.weight * used;
        let el = (1.0 - (resets_at - t_ms) as f64 / WEEK_MS as f64).clamp(0.0, 1.0);
        elapsed += share.weight * el * 100.0;
    }

    if total <= 0.0 {
        return PacePoint {
            usage: 0.0,
            elapsed: 0.0,
        };
    }

    PacePoint {
        usage: usage / total,
        elapsed: elapsed / total,
    }
}

/// Milliseconds of idling until elapsed time catches up to usage.
/// Returns `None` if not ahead of pace.
pub fn catch_up_ms(shares: &[WeeklyShare], now_ms: i64) -> Option<i64> {
    if shares.is_empty() {
        return None;
    }
    let current = pace_at(shares, now_ms);
    if current.usage - current.elapsed < PACE_TOLERANCE {
        return None;
    }
    let mut dt = CATCH_UP_STEP_MS;
    while dt < WEEK_MS {
        let p = pace_at(shares, now_ms + dt);
        if p.usage <= p.elapsed {
            return Some(dt);
        }
        dt += CATCH_UP_STEP_MS;
    }
    Some(WEEK_MS)
}

/// Formats durations as `"45m"`, `"8h 25m"`, `"8h"`, `"1d 4h"`, `"2d"`.
pub fn format_duration(ms: i64) -> String {
    let minutes = ((ms as f64) / 60_000.0).round().max(0.0) as i64;
    if minutes < 60 {
        return format!("{minutes}m");
    }
    let hours = minutes / 60;
    if hours < 24 {
        let rem_m = minutes % 60;
        return if rem_m != 0 {
            format!("{hours}h {rem_m}m")
        } else {
            format!("{hours}h")
        };
    }
    let days = hours / 24;
    let rem_h = hours % 24;
    if rem_h != 0 {
        format!("{days}d {rem_h}h")
    } else {
        format!("{days}d")
    }
}

/// Formats epoch milliseconds as local `"HH:MM"`.
pub fn format_time(ms: i64) -> String {
    match Local.timestamp_millis_opt(ms).single() {
        Some(dt) => dt.format("%H:%M").to_string(),
        None => "—".to_string(),
    }
}

/// Formats epoch milliseconds as local `"DD.MM HH:MM"`.
pub fn format_datetime(ms: i64) -> String {
    match Local.timestamp_millis_opt(ms).single() {
        Some(dt) => dt.format("%d.%m %H:%M").to_string(),
        None => "—".to_string(),
    }
}

pub fn catch_up_text(ms: i64, now_ms: i64) -> String {
    let target_ms = now_ms + ms;
    let same_day = match (
        Local.timestamp_millis_opt(now_ms).single(),
        Local.timestamp_millis_opt(target_ms).single(),
    ) {
        (Some(a), Some(b)) => a.date_naive() == b.date_naive(),
        _ => false,
    };
    let when = if same_day {
        format_time(target_ms)
    } else {
        format_datetime(target_ms)
    };
    format!("Idle {} → on pace at {}", format_duration(ms), when)
}

/// Finds the latest 5-hour sample and an earlier sample from the same window that is
/// between `RECENT_MIN_MS` (5 min) and `RECENT_MAX_MS` (30 min) older.
pub fn recent_pair(history: &[HistoryPoint], resets_at_ms: i64) -> Option<(HistoryPoint, HistoryPoint)> {
    let same: Vec<HistoryPoint> = history
        .iter()
        .copied()
        .filter(|h| (h.resets_at - resets_at_ms).abs() < 60_000)
        .collect();
    let last = *same.last()?;
    for prev in same.iter().rev().skip(1) {
        let dt = last.t - prev.t;
        if dt >= RECENT_MIN_MS {
            return if dt <= RECENT_MAX_MS {
                Some((*prev, last))
            } else {
                None
            };
        }
    }
    None
}

fn limit_forecast(
    limit_at_ms: f64,
    resets_at_ms: i64,
    at_reset: f64,
    basis: &str,
    now_ms: i64,
) -> Forecast {
    if limit_at_ms < resets_at_ms as f64 {
        let limit_i64 = limit_at_ms.round() as i64;
        let text = if limit_i64 <= now_ms {
            format!("At this pace ({basis}): at the limit now")
        } else {
            format!(
                "At this pace ({basis}): limit at {} (in {})",
                format_time(limit_i64),
                format_duration(limit_i64 - now_ms)
            )
        };
        Forecast {
            text,
            warning: true,
        }
    } else {
        Forecast {
            text: format!("At this pace ({basis}): ~{}% by reset", at_reset.round() as i64),
            warning: false,
        }
    }
}

/// 5-hour pace forecast: uses recent rate (5–30 min pair) if available, otherwise
/// falls back to the average rate since the 5-hour window started (after 10 min).
pub fn five_hour_forecast(
    window: &UsageWindow,
    now_ms: i64,
    history: &[HistoryPoint],
) -> Option<Forecast> {
    let resets_at = window.resets_at_ms?;
    let usage = window.utilization;
    if usage >= 100.0 {
        return None;
    }

    if let Some((prev, last)) = recent_pair(history, resets_at) {
        let dt = (last.t - prev.t) as f64;
        let basis = format!("last {} min", (dt / 60_000.0).round() as i64);
        let per_ms = (last.usage - prev.usage) / dt;
        if per_ms <= 0.0 {
            return Some(Forecast {
                text: format!("No new usage in the {basis}"),
                warning: false,
            });
        }
        let limit_at = last.t as f64 + (100.0 - last.usage) / per_ms;
        let at_reset = last.usage + per_ms * (resets_at - last.t) as f64;
        return Some(limit_forecast(limit_at, resets_at, at_reset, &basis, now_ms));
    }

    let starts_at = resets_at - FIVE_HOUR_MS;
    let elapsed_ms = (now_ms - starts_at).min(FIVE_HOUR_MS);
    if usage <= 0.0 || elapsed_ms < FORECAST_MIN_ELAPSED_MS {
        return None;
    }
    let per_ms = usage / elapsed_ms as f64;
    let limit_at = now_ms as f64 + (100.0 - usage) / per_ms;
    let at_reset = usage + per_ms * (resets_at - now_ms) as f64;
    let basis = format!("since {}", format_time(starts_at));
    Some(limit_forecast(limit_at, resets_at, at_reset, &basis, now_ms))
}

/// Appends the latest 5-hour reading to `history`, keeping at most 1 reading per minute
/// from the same window (up to `HISTORY_MAX` entries). Returns `true` if updated.
pub fn record_history(
    history: &mut Vec<HistoryPoint>,
    five_hour: Option<UsageWindow>,
    updated_at_ms: i64,
) -> bool {
    let Some(window) = five_hour else {
        return false;
    };
    let Some(resets_at) = window.resets_at_ms else {
        return false;
    };
    if updated_at_ms <= 0 {
        return false;
    }

    let mut filtered: Vec<HistoryPoint> = history
        .iter()
        .copied()
        .filter(|h| {
            (h.resets_at - resets_at).abs() < 60_000
                && h.t < updated_at_ms
                && (updated_at_ms - h.t) < FIVE_HOUR_MS
        })
        .collect();

    if filtered.len() >= 2 && (updated_at_ms - filtered[filtered.len() - 2].t) < HISTORY_STEP_MS {
        filtered.pop();
    }

    filtered.push(HistoryPoint {
        t: updated_at_ms,
        usage: window.utilization,
        resets_at,
    });

    if filtered.len() > HISTORY_MAX {
        let drop_n = filtered.len() - HISTORY_MAX;
        filtered.drain(0..drop_n);
    }

    *history = filtered;
    true
}

fn build_meter_view(
    title: &str,
    window: UsageWindow,
    elapsed: Option<f64>,
    now_text: Option<String>,
    note: Option<String>,
    note_warning: bool,
) -> MeterView {
    let usage = window.utilization;
    let (pace_text, pace_status) = match elapsed {
        Some(el) => {
            let diff = usage - el * 100.0;
            if diff.abs() < PACE_TOLERANCE {
                (Some("on pace".to_string()), Some(PaceStatus::Even))
            } else if diff > 0.0 {
                (
                    Some(format!("{}% over pace", diff.round() as i64)),
                    Some(PaceStatus::Over),
                )
            } else {
                (
                    Some(format!("{}% under pace", (-diff).round() as i64)),
                    Some(PaceStatus::Under),
                )
            }
        }
        None => (None, None),
    };

    let reset_text = window
        .resets_at_ms
        .map(|ms| format!("Resets: {}", format_datetime(ms)));

    MeterView {
        title: title.to_string(),
        usage,
        level: UsageLevel::from_usage(usage),
        elapsed,
        now_text,
        pace_text,
        pace_status,
        note,
        note_warning,
        reset_text,
    }
}

/// Computes the complete UI snapshot for a single account at `now_ms`.
pub fn build_account_snapshot(
    cfg: &AccountConfig,
    usage: Option<AccountUsage>,
    updated_at_ms: i64,
    loaded: bool,
    history: &[HistoryPoint],
    now_ms: i64,
) -> (AccountSnapshot, Option<WeeklyShare>) {
    let name = cfg.display_name();
    let plan_label = cfg.plan.header_label();

    let five_win = usage.and_then(|u| current_window(u.five_hour, now_ms));
    let seven_win = usage.and_then(|u| current_window(u.seven_day, now_ms));

    let mut parts = Vec::new();

    let five_meter = five_win.map(|w| {
        parts.push(format!("{}%", w.utilization.round() as i64));
        let forecast = five_hour_forecast(&w, now_ms, history);
        let (note, warn) = match forecast {
            Some(f) => (Some(f.text), f.warning),
            None => (None, false),
        };
        build_meter_view("5-Hour Usage", w, None, None, note, warn)
    });

    let seven_meter = seven_win.map(|w| {
        parts.push(format!("{}%", w.utilization.round() as i64));
        let elapsed = week_elapsed(&w, now_ms);
        let now_text = elapsed.map(week_day_text);
        let catch_up = match (elapsed, w.resets_at_ms) {
            (Some(_), Some(resets_at_ms)) => {
                let single = [WeeklyShare {
                    name: name.clone(),
                    weight: 1.0,
                    weight_int: 1,
                    usage: w.utilization,
                    resets_at_ms,
                }];
                catch_up_ms(&single, now_ms).map(|ms| catch_up_text(ms, now_ms))
            }
            _ => None,
        };
        build_meter_view("7-Day Usage", w, elapsed, now_text, catch_up, false)
    });

    let has_usage = usage.is_some();
    let panel_text = if has_usage {
        if parts.is_empty() {
            "—".to_string()
        } else {
            parts.join("/")
        }
    } else if loaded {
        "—".to_string()
    } else {
        "...".to_string()
    };

    let stale = has_usage && (now_ms - updated_at_ms > STALE_AFTER_MS);
    let status_text = if has_usage && parts.is_empty() {
        Some("No usage limits reported".to_string())
    } else {
        None
    };

    let updated_text = if !has_usage {
        if loaded {
            Some(format!(
                "No data yet. Add pace-meter-tap to the status line of Claude Code in {} (see Settings).",
                cfg.path
            ))
        } else {
            Some("Loading…".to_string())
        }
    } else if stale {
        Some(format!("Last updated {}", format_datetime(updated_at_ms)))
    } else {
        None
    };

    let weekly_share = seven_win.map(|w| WeeklyShare {
        name: name.clone(),
        weight: cfg.plan.weight(),
        weight_int: cfg.plan.weight_int(),
        usage: w.utilization,
        resets_at_ms: w.resets_at_ms.unwrap_or(now_ms + WEEK_MS),
    });

    let snapshot = AccountSnapshot {
        name,
        config_path: cfg.path.clone(),
        plan_label,
        five_hour: five_meter,
        seven_day: seven_meter,
        panel_text,
        has_usage,
        stale,
        status_text,
        updated_text,
    };

    (snapshot, weekly_share)
}

/// Computes the Combined weighted weekly view when 2 or more accounts report 7-day data.
pub fn build_combined_snapshot(shares: &[WeeklyShare], now_ms: i64) -> Option<CombinedSnapshot> {
    if shares.len() < 2 {
        return None;
    }
    let p = pace_at(shares, now_ms);
    let catch_up = catch_up_ms(shares, now_ms).map(|ms| catch_up_text(ms, now_ms));
    let weights_label = shares
        .iter()
        .map(|s| format!("{} ×{}", s.name, s.weight_int))
        .collect::<Vec<_>>()
        .join(" · ");
    let meter = build_meter_view(
        "7-Day Usage",
        UsageWindow {
            utilization: p.usage,
            resets_at_ms: None,
        },
        Some(p.elapsed / 100.0),
        Some(format!("Now: {}% of week (weighted)", p.elapsed.round() as i64)),
        catch_up,
        false,
    );
    Some(CombinedSnapshot {
        weights_label,
        meter,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_duration_matches_extension() {
        assert_eq!(format_duration(45 * 60_000), "45m");
        assert_eq!(format_duration((8 * 60 + 25) * 60_000), "8h 25m");
        assert_eq!(format_duration(8 * 60 * 60_000), "8h");
        assert_eq!(format_duration((24 + 4) * 60 * 60_000), "1d 4h");
        assert_eq!(format_duration(48 * 60 * 60_000), "2d");
    }

    #[test]
    fn week_elapsed_and_day_text() {
        let now = 1_700_000_000_000_i64;
        let resets_at = now + (WEEK_MS / 2);
        let w = UsageWindow {
            utilization: 50.0,
            resets_at_ms: Some(resets_at),
        };
        let el = week_elapsed(&w, now).unwrap();
        assert!((el - 0.5).abs() < 1e-6);
        assert_eq!(week_day_text(el), "Now: day 4 of 7 (50%)");
    }

    #[test]
    fn catch_up_returns_none_when_under_or_on_pace() {
        let now = 1_700_000_000_000_i64;
        let share = WeeklyShare {
            name: "work".into(),
            weight: 1.0,
            weight_int: 1,
            usage: 40.5,
            resets_at_ms: now + (WEEK_MS * 60) / 100, // 40% elapsed
        };
        assert_eq!(catch_up_ms(&[share], now), None);
    }

    #[test]
    fn catch_up_detects_over_pace() {
        let now = 1_700_000_000_000_i64;
        let share = WeeklyShare {
            name: "work".into(),
            weight: 1.0,
            weight_int: 1,
            usage: 60.0,
            resets_at_ms: now + (WEEK_MS / 2), // 50% elapsed
        };
        let ms = catch_up_ms(&[share], now).expect("should need catch-up time");
        // 10% of 7 days = 16.8 hours = 1008 minutes -> rounded up to 5m step = 1010m
        assert_eq!(ms, 1010 * 60_000);
    }

    #[test]
    fn five_hour_forecast_uses_recent_pair() {
        let now = 1_700_000_000_000_i64;
        let resets_at = now + 3 * 60 * 60 * 1000; // 3 hours left
        let history = vec![
            HistoryPoint {
                t: now - 10 * 60_000,
                usage: 20.0,
                resets_at,
            },
            HistoryPoint {
                t: now,
                usage: 40.0,
                resets_at,
            },
        ];
        let w = UsageWindow {
            utilization: 40.0,
            resets_at_ms: Some(resets_at),
        };
        let forecast = five_hour_forecast(&w, now, &history).expect("forecast");
        assert!(forecast.warning);
        assert!(forecast.text.contains("last 10 min"));
        assert!(forecast.text.contains("in 30m"));
    }

    #[test]
    fn record_history_deduplicates_within_one_minute() {
        let resets_at = 1_700_010_000_000_i64;
        let mut history = Vec::new();
        let w1 = Some(UsageWindow {
            utilization: 10.0,
            resets_at_ms: Some(resets_at),
        });
        let w2 = Some(UsageWindow {
            utilization: 12.0,
            resets_at_ms: Some(resets_at),
        });
        let w3 = Some(UsageWindow {
            utilization: 14.0,
            resets_at_ms: Some(resets_at),
        });
        assert!(record_history(&mut history, w1, 1_700_000_000_000));
        assert!(record_history(&mut history, w2, 1_700_000_020_000));
        assert!(record_history(&mut history, w3, 1_700_000_040_000));
        assert_eq!(history.len(), 2);
        assert_eq!(history[1].usage, 14.0);
    }

    #[test]
    fn combined_weights_accounts_by_plan() {
        let now = 1_700_000_000_000_i64;
        let shares = vec![
            WeeklyShare {
                name: "personal".into(),
                weight: 1.0,
                weight_int: 1,
                usage: 100.0,
                resets_at_ms: now + WEEK_MS / 2,
            },
            WeeklyShare {
                name: "work".into(),
                weight: 5.0,
                weight_int: 5,
                usage: 40.0,
                resets_at_ms: now + WEEK_MS / 2,
            },
        ];
        let combined = build_combined_snapshot(&shares, now).expect("combined");
        // (1*100 + 5*40) / 6 = 50%
        assert!((combined.meter.usage - 50.0).abs() < 1e-6);
        assert_eq!(combined.weights_label, "personal ×1 · work ×5");
    }
}
