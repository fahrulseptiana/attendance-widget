# Attendance

[![Release](https://github.com/fahrulseptiana/attendance-widget/actions/workflows/release.yml/badge.svg)](https://github.com/fahrulseptiana/attendance-widget/actions/workflows/release.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

A Windows desktop widget that shows the time and opens your attendance forms — one for
clocking in, one for clocking out — and reminds you when it is time.

## Features

- Clock and date, sitting on the desktop (no taskbar button, no Alt-Tab entry).
- **Clock In** / **Clock Out** rows: open the configured form, then show `✓ done 09:02` for
  the rest of that day instead of offering the action again.
- Windows notification at 09:00 and 18:00 (configurable); its **Open form** button does the
  same as the row.
- Starts in the top-right corner; remembers where you dragged it for the next manual launch.
- Tray icon with *Open* / *Exit*.

## Install

Download `Attendance-<version>-setup.exe` from
[Releases](https://github.com/fahrulseptiana/attendance-widget/releases) and run it. It installs
for the current user only (no admin rights): Start menu entry, optional desktop icon, optional
auto-start. Everything is removable from *Settings → Apps*.

## Configure

The gear icon opens the settings panel — times, form URLs, always-on-top, quit. The same values
live in `%APPDATA%\attendance-widget\config.json`:

```json
{
  "clock_in":  { "time": "09:00", "url": "https://forms.gle/…" },
  "clock_out": { "time": "18:00", "url": "https://forms.gle/…" },
  "always_on_top": false
}
```

Uninstalling keeps this file, so your URLs survive.

## Build

```bash
cargo build --release
powershell -ExecutionPolicy Bypass -File installer\build.ps1   # -> dist\Attendance-<version>-setup.exe
```

Needs Rust (MSVC toolchain) and Inno Setup 6 for the installer. Pushing a `v*` tag builds the
installer and publishes it as a release.

## Roadmap

- [ ] Code signing for the installer via [SignPath Foundation](https://signpath.org) (free for
  open-source projects), for a later release.

## License

MIT — see [LICENSE](LICENSE).
