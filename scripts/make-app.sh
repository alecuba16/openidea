#!/usr/bin/env bash
# Wraps the debug openidea-gpui binary into OpenIDEA.app so macOS AX
# (Accessibility) can resolve the app. Unbundled CLI binaries hang AXUIElement
# clients because there is no bundle identity to resolve against.
# Debug/dev convenience only, not wired into any release build.
#
# AX findings (macOS 26, GPUI 0.3.15 via accesskit):
#   - Bundling is necessary but not sufficient. AXUIElementCopyAttributeValue
#     for AXWindows on the app element returns 0 windows while the app is not
#     frontmost, so System Events style "window 1 of process" queries are dead
#     in the background.
#   - What works: AXUIElementCopyElementAtPosition(systemWide, x, y) resolves
#     the full element under any visible window, background or not. AXPress on
#     buttons and set AXValue on text fields both succeed without stealing focus.
#   - ElementAtPosition resolves per Space, so probe coordinates must be on the
#     app's current Space.
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "$0")/.." && pwd)"
APP_NAME="OpenIDEA"
APP_DIR="$REPO_ROOT/build/${APP_NAME}.app"
CONTENTS="$APP_DIR/Contents"
MACOS="$CONTENTS/MacOS"

BIN="$REPO_ROOT/target/debug/openidea-gpui"
if [[ ! -x "$BIN" ]]; then
  echo "error: $BIN not found, build first with cargo build -p ide-gpui-shell" >&2
  exit 1
fi

rm -rf "$APP_DIR"
mkdir -p "$MACOS"
cp "$BIN" "$MACOS/openidea-gpui"

cat > "$CONTENTS/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>OpenIDEA</string>
  <key>CFBundleDisplayName</key><string>OpenIDEA</string>
  <key>CFBundleIdentifier</key><string>dev.openidea.gpui</string>
  <key>CFBundleVersion</key><string>0.1.0</string>
  <key>CFBundleShortVersionString</key><string>0.1.0</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleExecutable</key><string>openidea-gpui</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>LSApplicationCategoryType</key><string>public.app-category.developer-tools</string>
</dict>
</plist>
PLIST

echo "built $APP_DIR"
echo "launch: open \"$APP_DIR\" --args ~/Documents/projects/openidea"
echo "   or:  \"$MACOS/openidea-gpui\" ~/Documents/projects/openidea"