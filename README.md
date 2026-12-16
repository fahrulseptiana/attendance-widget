# Attendance

[![Release](https://github.com/fahrulseptiana/attendance-widget/actions/workflows/release.yml/badge.svg)](https://github.com/fahrulseptiana/attendance-widget/actions/workflows/release.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

A Windows and macOS desktop widget that shows the time and opens your attendance forms — one for
clocking in, one for clocking out — and reminds you when it is time.

## Features

- Clock and date, sitting on the desktop (no taskbar button, no Alt-Tab entry; `LSUIElement` on
  macOS).
- **Clock In** / **Clock Out** rows: open the configured form, then show `✓ done 09:02` for
  the rest of that day instead of offering the action again.
- Windows toast / macOS notification at 09:00 and 18:00 (configurable); its **Open form**
  action does the same as the row.
- Starts in the top-right corner; remembers where you dragged it for the next manual launch.
- Tray icon (Windows notification area / macOS menu bar) with *Open* / *Exit*.

## Install

Download `Attendance-<version>-setup.exe` from
[Releases](https://github.com/fahrulseptiana/attendance-widget/releases) and run it. It installs
for the current user only (no admin rights): Start menu entry, optional desktop icon, optional
auto-start. Everything is removable from *Settings → Apps*.

### macOS

Download `Attendance-<version>-macos-universal.dmg` from
[Releases](https://github.com/fahrulseptiana/attendance-widget/releases) (or build it with
`bash macos/package.sh`) and copy `Attendance.app` to Applications. The universal binary
contains both Apple Silicon and Intel slices. To install for the current user with a
LoginAgent that starts it at sign-in (`--autostart`):

```bash
bash macos/install.sh   # dist/macos/Attendance.app -> ~/Applications, loads LoginAgent
bash macos/uninstall.sh # removes the app and LoginAgent; keeps config
```

## Configure

The gear icon opens the settings panel — times, form URLs, always-on-top, quit. The same values
live in `%APPDATA%\attendance-widget\config.json` on Windows and
`~/Library/Application Support/attendance-widget/config.json` on macOS:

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
bash macos/package.sh   # -> dist/Attendance-<version>-macos-universal.dmg + dist/macos/Attendance.app
```

Needs Rust; on macOS both targets (`rustup target add aarch64-apple-darwin x86_64-apple-darwin`)
and the Xcode command-line tools; on Windows the MSVC toolchain and Inno Setup 6 for the
installer. Pushing a `v*` tag builds the Windows installer and macOS disk image and publishes
them as a release.

## Roadmap

- [ ] Code signing for the installer via [SignPath Foundation](https://signpath.org) (free for
  open-source projects), for a later release.
- [ ] Developer ID signing and notarization for the macOS app bundle.

## License

MIT — see [LICENSE](LICENSE).
