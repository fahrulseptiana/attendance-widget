#!/usr/bin/env bash
set -euo pipefail

APP_NAME="Attendance"
LABEL="com.fahrulseptiana.attendance"
INSTALL_DIR="${1:-$HOME/Applications}"
APP_DEST="$INSTALL_DIR/${APP_NAME}.app"
PLIST_DEST="$HOME/Library/LaunchAgents/${LABEL}.plist"

launchctl bootout "gui/$(id -u)/$LABEL" >/dev/null 2>&1 || true
pkill -x attendance-widget >/dev/null 2>&1 || true
rm -f "$PLIST_DEST"
rm -rf "$APP_DEST"

echo "Removed $APP_DEST and $PLIST_DEST"
echo "Config in ~/Library/Application Support/attendance-widget was kept."
