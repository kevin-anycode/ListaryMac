#!/usr/bin/env bash
# Build ListaryMac.app (universal-free, current architecture) into dist/ListaryMac.app.
set -euo pipefail
cd "$(dirname "$0")/.."

APP_NAME="ListaryMac"
BUNDLE="dist/${APP_NAME}.app"
VERSION="$(grep -m1 '^version' Cargo.toml | sed -E 's/.*"([^"]+)".*/\1/')"

echo "==> Building release binary"
cargo build --release

echo "==> Rendering app icon"
mkdir -p assets build/icon.iconset
./target/release/listary-mac --make-icon assets/AppIcon-1024.png

# Generate the .icns iconset from the 1024px master.
sips -z 16 16     assets/AppIcon-1024.png --out build/icon.iconset/icon_16x16.png >/dev/null
sips -z 32 32     assets/AppIcon-1024.png --out build/icon.iconset/icon_16x16@2x.png >/dev/null
sips -z 32 32     assets/AppIcon-1024.png --out build/icon.iconset/icon_32x32.png >/dev/null
sips -z 64 64     assets/AppIcon-1024.png --out build/icon.iconset/icon_32x32@2x.png >/dev/null
sips -z 128 128   assets/AppIcon-1024.png --out build/icon.iconset/icon_128x128.png >/dev/null
sips -z 256 256   assets/AppIcon-1024.png --out build/icon.iconset/icon_128x128@2x.png >/dev/null
sips -z 256 256   assets/AppIcon-1024.png --out build/icon.iconset/icon_256x256.png >/dev/null
sips -z 512 512   assets/AppIcon-1024.png --out build/icon.iconset/icon_256x256@2x.png >/dev/null
sips -z 512 512   assets/AppIcon-1024.png --out build/icon.iconset/icon_512x512.png >/dev/null
cp                assets/AppIcon-1024.png          build/icon.iconset/icon_512x512@2x.png
iconutil -c icns build/icon.iconset -o build/AppIcon.icns

echo "==> Assembling ${BUNDLE}"
rm -rf "$BUNDLE"
mkdir -p "$BUNDLE/Contents/MacOS" "$BUNDLE/Contents/Resources"
cp target/release/listary-mac "$BUNDLE/Contents/MacOS/listary-mac"
cp build/AppIcon.icns "$BUNDLE/Contents/Resources/AppIcon.icns"

cat > "$BUNDLE/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDevelopmentRegion</key>
    <string>zh_CN</string>
    <key>CFBundleDisplayName</key>
    <string>${APP_NAME}</string>
    <key>CFBundleExecutable</key>
    <string>listary-mac</string>
    <key>CFBundleIconFile</key>
    <string>AppIcon</string>
    <key>CFBundleIdentifier</key>
    <string>com.listarymac.app</string>
    <key>CFBundleInfoDictionaryVersion</key>
    <string>6.0</string>
    <key>CFBundleName</key>
    <string>${APP_NAME}</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>${VERSION}</string>
    <key>CFBundleVersion</key>
    <string>${VERSION}</string>
    <key>LSApplicationCategoryType</key>
    <string>public.app-category.utilities</string>
    <key>LSMinimumSystemVersion</key>
    <string>12.0</string>
    <key>LSUIElement</key>
    <true/>
    <key>NSHighResolutionCapable</key>
    <true/>
    <key>NSHumanReadableCopyright</key>
    <string>MIT License · Inspired by Listary for Windows</string>
    <key>NSPrincipalClass</key>
    <string>NSApplication</string>
</dict>
</plist>
PLIST

# Ad-hoc signature so macOS can attach Accessibility permission to the bundle on this machine.
codesign --force --deep --sign - "$BUNDLE" >/dev/null 2>&1 || true

echo "==> Built ${BUNDLE}"
echo "    Open with: open \"${BUNDLE}\""
echo "    Or install: ./scripts/install.sh"
