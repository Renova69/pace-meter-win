# Pace Meter for Claude Code (Windows 10 Rust Port)

A native Windows 10 Rust port of the [Pace Meter GNOME Shell extension](https://github.com/a-katsarov/pace-meter).

Shows your Claude Code **5-hour** and **7-day** usage limits right from the Windows 10 system tray and an optional always-on-top mini bar — including weekly pace with day marks, how long to idle before you are back on pace, a 5-hour pace forecast, and a combined weighted weekly view across multiple accounts.

- **Zero network requests** and **zero credential access**: reads only the `rate_limits` JSON that Claude Code passes to its `statusLine` command.
- **No bash or `jq` required**: ships with a tiny native `pace-meter-tap.exe` helper (~2 ms startup) that records limits atomically and forwards stdin untouched to any existing status line command.

> Not affiliated with or endorsed by Anthropic. Claude and Claude Code are trademarks of Anthropic, PBC.

---

## Features

- **Windows 10 System Tray Icon**:
  - Dynamically renders your 5-hour and 7-day bars with the blue "now" marker directly in the tray icon (dimmed when stale > 30 min).
  - Hover tooltip summarizes all tracked accounts and combined weekly pace.
  - **Left-click** opens the dark **Flyout Popup** anchored above the tray.
  - **Right-click** menu: Show/Hide Pace Meter, Show Mini Bar, Refresh Now, Settings…, Start with Windows, Quit.
- **Optional Always-On-Top Mini Bar**:
  - Compact frameless dark strip matching the GNOME top bar (icon + dual 40px bars with blue "now" marker + `24%/61%` text, configurable to `Text`, `Progress Bar`, or `Both`).
  - Drag anywhere to position (remembers its last position). Left-click opens the Flyout; right-click opens Settings.
- **Full Pace & Forecast Engine** (`pace-meter-core`):
  - Multi-account tracking (`CLAUDE_CONFIG_DIR`, default `~/.claude`) with plan weights (`Pro 1x`, `Max 5x`, `Ultra 10x`, `Team Standard 1x`, `Team Premium 5x`).
  - 7-day progress bar with 6 day-divider ticks, white "now" marker, `% over/under/on pace`, and `Idle Xh Ym → on pace at HH:MM`.
  - 5-hour usage forecast using recent 5–30 min usage rate (persisted in `%LOCALAPPDATA%\pace-meter\state\`), falling back to average rate since window start.
  - Combined weighted 7-day view when 2+ accounts have data.
  - Instant filesystem watching (`ReadDirectoryChangesW` with 500 ms debounce) plus configurable periodic refresh (10–600 s).

---

## Getting the Windows `.exe` via GitHub Actions

1. Push this folder to a GitHub repository.
2. Open the **Actions** tab → **Build Windows Release** (triggers automatically on push, or click **Run workflow**).
3. Download the **`pace-meter-windows-x64`** artifact zip containing:
   - `pace-meter.exe` — GUI tray / flyout / mini bar app
   - `pace-meter-tap.exe` — fast status line tap CLI for Claude Code
4. Extract both `.exe` files into the same folder (for example `C:\Tools\pace-meter\`) and launch `pace-meter.exe`.

*(Pushing a git tag such as `v0.1.0` automatically creates a GitHub Release with the zip attached.)*

---

## Connecting Claude Code (`statusLine`)

Open **Settings** (from the Flyout or right-click tray menu) and click **Copy settings.json snippet**.

Add it to `%USERPROFILE%\.claude\settings.json` (and any additional `CLAUDE_CONFIG_DIR` folders you track):

```json
{
  "statusLine": {
    "type": "command",
    "command": "C:\\Tools\\pace-meter\\pace-meter-tap.exe"
  }
}
```

### Chaining with an existing status line command

Append your existing status line command after `pace-meter-tap.exe` — it receives the exact same stdin JSON and renders your status line normally:

```json
{
  "statusLine": {
    "type": "command",
    "command": "C:\\Tools\\pace-meter\\pace-meter-tap.exe node C:\\path\\to\\my-statusline.js"
  }
}
```

### Local Data Paths (Windows 10)

- Config: `%APPDATA%\pace-meter\config.json`
- Live statusline snapshots: `%LOCALAPPDATA%\pace-meter\live\*.json`
- 5-hour history state: `%LOCALAPPDATA%\pace-meter\state\*.json`
- Autostart (when enabled in Settings or tray menu): `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\PaceMeter`

---

## Building Locally on Windows 10

Install Rust via [rustup.rs](https://rustup.rs/) (MSVC toolchain with Visual Studio Build Tools), then run:

```powershell
cargo test --workspace
cargo build --workspace --release
```

Outputs will be in `target\release\pace-meter.exe` and `target\release\pace-meter-tap.exe`.

---

## Workspace Layout

- `crates/pace-meter-core` — Pure Rust pace/catch-up/forecast math, config, path normalization, atomic file I/O, and unit tests.
- `crates/pace-meter-tap` — Tiny console binary (~2 ms startup, zero GUI deps) invoked by Claude Code's `statusLine`.
- `crates/pace-meter-app` — Windows 10 `eframe`/`egui` + native `tray-icon` GUI app (System Tray, Flyout Popup, Always-On-Top Mini Bar, Settings).

## License

Licensed under **GPL-3.0-or-later** (see [LICENSE](LICENSE)), preserving attribution to Anton Katsarov (`pace-meter`) and Baptiste-Pasquier (`Claude Code Usage`, see [LICENSE-MIT](LICENSE-MIT)).
