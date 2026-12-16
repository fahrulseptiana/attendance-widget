#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

export PATH="$HOME/.cargo/bin:$PATH"
export MACOSX_DEPLOYMENT_TARGET="${MACOSX_DEPLOYMENT_TARGET:-11.0}"
export ATTENDANCE_ICON_PATH="$ROOT/target/macos/Attendance.icns"

VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n1)"
if [ -z "$VERSION" ]; then
	echo "could not read version from Cargo.toml" >&2
	exit 1
fi

APP_NAME="Attendance"
EXE_NAME="attendance-widget"
APP="$ROOT/dist/macos/${APP_NAME}.app"
DMG="$ROOT/dist/${APP_NAME}-${VERSION}-macos-universal.dmg"

echo "Building $APP_NAME $VERSION (x86_64 + arm64)..."
cargo build --release --target x86_64-apple-darwin
cargo build --release --target aarch64-apple-darwin

if [ ! -f "$ATTENDANCE_ICON_PATH" ]; then
	echo "missing generated icon at $ATTENDANCE_ICON_PATH" >&2
	exit 1
fi

rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"

lipo -create \
	"$ROOT/target/x86_64-apple-darwin/release/$EXE_NAME" \
	"$ROOT/target/aarch64-apple-darwin/release/$EXE_NAME" \
	-output "$APP/Contents/MacOS/$EXE_NAME"
chmod +x "$APP/Contents/MacOS/$EXE_NAME"

cp "$ATTENDANCE_ICON_PATH" "$APP/Contents/Resources/${APP_NAME}.icns"
awk -v version="$VERSION" '{gsub(/__VERSION__/, version); print}' \
	"$ROOT/macos/Info.plist.in" > "$APP/Contents/Info.plist"
printf 'APPL????' > "$APP/Contents/PkgInfo"

if command -v plutil >/dev/null 2>&1; then
	plutil -lint "$APP/Contents/Info.plist" >/dev/null
fi

if command -v codesign >/dev/null 2>&1; then
	echo "Signing ad hoc..."
	codesign --force --sign - --timestamp=none "$APP"
	codesign --verify --strict "$APP"
fi

if command -v hdiutil >/dev/null 2>&1; then
	echo "Creating disk image..."
	STAGE="$ROOT/target/macos/dmg-root"
	rm -rf "$STAGE"
	mkdir -p "$STAGE"
	cp -R "$APP" "$STAGE/"
	ln -s /Applications "$STAGE/Applications"
	rm -f "$DMG"
	hdiutil create -quiet -volname "$APP_NAME $VERSION" -srcfolder "$STAGE" \
		-ov -format UDZO "$DMG"
fi

echo
lipo -info "$APP/Contents/MacOS/$EXE_NAME"
echo "Built $APP"
if [ -f "$DMG" ]; then
	echo "Built $DMG"
fi
