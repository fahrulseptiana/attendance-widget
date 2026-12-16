#!/usr/bin/env bash
# Installs Attendance.app into ~/Applications (or a directory given as $2) and
# loads a per-user LoginAgent that starts it with --autostart at sign-in.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
APP_SOURCE="${1:-$ROOT/dist/macos/Attendance.app}"
INSTALL_DIR="${2:-$HOME/Applications}"

APP_NAME="Attendance"
LABEL="com.fahrulseptiana.attendance"
APP_DEST="$INSTALL_DIR/${APP_NAME}.app"
PLIST_SOURCE="$ROOT/macos/${LABEL}.plist.in"
AGENT_DIR="$HOME/Library/LaunchAgents"
PLIST_DEST="$AGENT_DIR/${LABEL}.plist"
EXECUTABLE="$APP_DEST/Contents/MacOS/attendance-widget"

if [ ! -d "$APP_SOURCE" ]; then
	echo "No app bundle at $APP_SOURCE" >&2
	echo "Run macos/package.sh first, or pass the path to a .app bundle." >&2
	exit 1
fi

# Stop the old instance before replacing its bundle.
launchctl bootout "gui/$(id -u)/$LABEL" >/dev/null 2>&1 || true
pkill -x attendance-widget >/dev/null 2>&1 || true

mkdir -p "$INSTALL_DIR" "$AGENT_DIR"
rm -rf "$APP_DEST"
cp -R "$APP_SOURCE" "$APP_DEST"
xattr -dr com.apple.quarantine "$APP_DEST" >/dev/null 2>&1 || true

awk -v executable="$EXECUTABLE" \
	'{gsub(/__EXECUTABLE__/, executable); print}' \
	"$PLIST_SOURCE" > "$PLIST_DEST"
plutil -lint "$PLIST_DEST" >/dev/null

launchctl bootstrap "gui/$(id -u)" "$PLIST_DEST"
launchctl enable "gui/$(id -u)/$LABEL" >/dev/null 2>&1 || true

echo "Installed $APP_DEST"
echo "Login agent loaded from $PLIST_DEST (runs with --autostart at sign-in)"
