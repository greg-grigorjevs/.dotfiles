#!/usr/bin/env bash
set -euo pipefail

APP_NAME="ZbxHubLink"
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PROJECT_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
BUILD_DIR="$PROJECT_DIR/build"
APP_BUNDLE="$BUILD_DIR/${APP_NAME}.app"
INSTALL_PATH="/Applications/${APP_NAME}.app"

RUN_AFTER=0
if [[ "${1:-}" == "--run" ]]; then
  RUN_AFTER=1
fi

rm -rf "$APP_BUNDLE"
mkdir -p "$APP_BUNDLE/Contents/MacOS" "$APP_BUNDLE/Contents/Resources"

echo "Compiling ${APP_NAME}..."
swiftc -O "$PROJECT_DIR/main.swift" -o "$APP_BUNDLE/Contents/MacOS/${APP_NAME}"

cat > "$APP_BUNDLE/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleExecutable</key>
  <string>ZbxHubLink</string>
  <key>CFBundleIdentifier</key>
  <string>com.local.zbx-hub-link</string>
  <key>CFBundleName</key>
  <string>ZbxHubLink</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>CFBundleShortVersionString</key>
  <string>1.0</string>
  <key>CFBundleVersion</key>
  <string>1</string>
  <key>LSBackgroundOnly</key>
  <true/>
  <key>CFBundleURLTypes</key>
  <array>
    <dict>
      <key>CFBundleURLName</key>
      <string>ZbxHub Ticket Link</string>
      <key>CFBundleURLSchemes</key>
      <array>
        <string>zbx-hub</string>
      </array>
    </dict>
  </array>
</dict>
</plist>
PLIST

if [[ -x "$HOME/.dotfiles/bin/sign-dev-app" ]]; then
  "$HOME/.dotfiles/bin/sign-dev-app" "$APP_BUNDLE"
else
  codesign --force --deep --sign - "$APP_BUNDLE"
  codesign --verify --deep --strict "$APP_BUNDLE"
fi

pkill -x "$APP_NAME" >/dev/null 2>&1 || true
rm -rf "$INSTALL_PATH"
cp -R "$APP_BUNDLE" "$INSTALL_PATH"
codesign --verify --deep --strict "$INSTALL_PATH"

LSREGISTER="/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister"
if [[ -x "$LSREGISTER" ]]; then
  "$LSREGISTER" -f "$INSTALL_PATH"
fi

echo "Installed and registered ${INSTALL_PATH} for zbx-hub:// URLs."
if [[ "$RUN_AFTER" -eq 1 ]]; then
  open -a "$INSTALL_PATH"
fi
