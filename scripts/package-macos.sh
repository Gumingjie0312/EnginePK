#!/usr/bin/env bash
# Build a macOS .dmg containing EnginePK.app from a staged release directory.
# Usage: scripts/package-macos.sh <version> <macos-arm64|macos-x64> <stage-dir> <out-dir>
set -euo pipefail

if [ "$#" -ne 4 ]; then
  echo "usage: $0 <version> <macos-arm64|macos-x64> <stage-dir> <out-dir>" >&2
  exit 2
fi
VERSION="$1"
PLATFORM="$2"
STAGE="$3"
OUT="$4"

case "$PLATFORM" in
  macos-arm64|macos-x64) ;;
  *) echo "unsupported macOS platform: $PLATFORM" >&2; exit 2 ;;
esac
if ! command -v hdiutil >/dev/null 2>&1; then
  echo "hdiutil is required (run this script on macOS)" >&2
  exit 1
fi

mkdir -p "$OUT"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
DMGROOT="$WORK/dmgroot"
APP="$DMGROOT/EnginePK.app"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"

install -m 0755 "$STAGE/enginepk-gui" "$APP/Contents/MacOS/enginepk-gui"
install -m 0755 "$STAGE/enginepk" "$APP/Contents/MacOS/enginepk"
for file in README.md README.en.md LICENSE THIRD_PARTY_NOTICES.md CHANGELOG.md config.json; do
  [ -f "$STAGE/$file" ] && install -m 0644 "$STAGE/$file" "$APP/Contents/Resources/$file"
done
for dir in assets docs samples; do
  [ -d "$STAGE/$dir" ] && cp -R "$STAGE/$dir" "$APP/Contents/Resources/$dir"
done

cat > "$APP/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>EnginePK</string>
  <key>CFBundleDisplayName</key><string>EnginePK 机斗</string>
  <key>CFBundleIdentifier</key><string>com.gumingjie.enginepk</string>
  <key>CFBundleVersion</key><string>$VERSION</string>
  <key>CFBundleShortVersionString</key><string>$VERSION</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleExecutable</key><string>enginepk-gui</string>
  <key>CFBundleIconFile</key><string>enginepk</string>
  <key>LSMinimumSystemVersion</key><string>10.15</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>CFBundleDevelopmentRegion</key><string>zh_CN</string>
</dict>
</plist>
EOF

# Build the .icns from the original PNG using the macOS toolchain.
ICONSET="$WORK/enginepk.iconset"
mkdir -p "$ICONSET"
SOURCE_ICON="$STAGE/assets/icon.png"
if [ -f "$SOURCE_ICON" ] && command -v sips >/dev/null 2>&1 && command -v iconutil >/dev/null 2>&1; then
  for size in 16 32 128 256 512; do
    sips -z "$size" "$size" "$SOURCE_ICON" --out "$ICONSET/icon_${size}x${size}.png" >/dev/null 2>&1 || true
    double=$((size * 2))
    sips -z "$double" "$double" "$SOURCE_ICON" --out "$ICONSET/icon_${size}x${size}@2x.png" >/dev/null 2>&1 || true
  done
  if ! iconutil -c icns "$ICONSET" -o "$APP/Contents/Resources/enginepk.icns" >/dev/null 2>&1; then
    cp "$SOURCE_ICON" "$APP/Contents/Resources/enginepk.png"
  fi
elif [ -f "$SOURCE_ICON" ]; then
  cp "$SOURCE_ICON" "$APP/Contents/Resources/enginepk.png"
fi

# Ad-hoc signature helps Gatekeeper/LaunchServices accept an unsigned local app.
if command -v codesign >/dev/null 2>&1; then
  codesign --force --deep --sign - "$APP" >/dev/null 2>&1 || true
fi
ln -s /Applications "$DMGROOT/Applications"

DMG="$OUT/enginepk-${VERSION}-${PLATFORM}.dmg"
hdiutil create -volname "EnginePK $VERSION" -srcfolder "$DMGROOT" -ov -format UDZO "$DMG" >/dev/null
echo "Built $DMG"
hdiutil verify "$DMG" >/dev/null
