#!/usr/bin/env bash
# Build Linux .deb and .rpm packages from a staged release directory.
# Usage: scripts/package-linux.sh <version> <linux-x64|linux-arm64> <stage-dir> <out-dir>
set -euo pipefail

if [ "$#" -ne 4 ]; then
  echo "usage: $0 <version> <linux-x64|linux-arm64> <stage-dir> <out-dir>" >&2
  exit 2
fi
VERSION="$1"
PLATFORM="$2"
STAGE="$3"
OUT="$4"

case "$PLATFORM" in
  linux-x64)   DEB_ARCH=amd64; RPM_ARCH=x86_64 ;;
  linux-arm64) DEB_ARCH=arm64; RPM_ARCH=aarch64 ;;
  *) echo "unsupported Linux platform: $PLATFORM" >&2; exit 2 ;;
esac

mkdir -p "$OUT"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
ROOT="$WORK/root"
mkdir -p "$ROOT/DEBIAN" "$ROOT/usr/bin" "$ROOT/usr/lib/enginepk" \
  "$ROOT/usr/share/enginepk" "$ROOT/usr/share/doc/enginepk" \
  "$ROOT/usr/share/applications" "$ROOT/usr/share/icons/hicolor/256x256/apps"

install -m 0755 "$STAGE/enginepk" "$ROOT/usr/lib/enginepk/enginepk"
install -m 0755 "$STAGE/enginepk-gui" "$ROOT/usr/lib/enginepk/enginepk-gui"

# Launchers keep the user's configuration in ~/.config/enginepk, initialized from
# the packaged default config, and run the real binaries from /usr/lib/enginepk.
for name in enginepk enginepk-gui; do
  cat > "$ROOT/usr/bin/$name" <<EOF
#!/bin/sh
set -eu
DIR="\${XDG_CONFIG_HOME:-\$HOME/.config}/enginepk"
mkdir -p "\$DIR"
if [ ! -f "\$DIR/config.json" ] && [ -f /usr/share/enginepk/config.json ]; then
  cp /usr/share/enginepk/config.json "\$DIR/config.json" 2>/dev/null || true
fi
export ENGINEPK_CONFIG_DIR="\$DIR"
exec /usr/lib/enginepk/$name "\$@"
EOF
  chmod 0755 "$ROOT/usr/bin/$name"
done

for file in README.md README.en.md LICENSE THIRD_PARTY_NOTICES.md CHANGELOG.md; do
  [ -f "$STAGE/$file" ] && install -m 0644 "$STAGE/$file" "$ROOT/usr/share/doc/enginepk/$file"
done
install -m 0644 "$STAGE/config.json" "$ROOT/usr/share/enginepk/config.json"
for dir in assets docs samples; do
  [ -d "$STAGE/$dir" ] && cp -R "$STAGE/$dir" "$ROOT/usr/share/enginepk/$dir"
done
if [ -f "$STAGE/assets/icon.png" ]; then
  install -m 0644 "$STAGE/assets/icon.png" "$ROOT/usr/share/icons/hicolor/256x256/apps/enginepk.png"
fi
cat > "$ROOT/usr/share/applications/enginepk.desktop" <<'EOF'
[Desktop Entry]
Type=Application
Name=EnginePK
Name[zh_CN]=EnginePK 机斗
Comment=Chinese Chess UCI/UCCI engine match runner
Exec=enginepk-gui
Icon=enginepk
Terminal=false
Categories=Game;BoardGame;
StartupNotify=true
EOF
chmod 0644 "$ROOT/usr/share/applications/enginepk.desktop"

# Debian package
cat > "$ROOT/DEBIAN/control" <<EOF
Package: enginepk
Version: $VERSION
Section: games
Priority: optional
Architecture: $DEB_ARCH
Maintainer: EnginePK Contributors <noreply@example.com>
Installed-Size: $(du -sk "$ROOT" | cut -f1)
Depends: libc6, libgl1, libx11-6, libxi6, libxcursor1, libxrandr2, libxkbcommon0, libwayland-client0, libfontconfig1
Description: Chinese Chess engine match runner (native GUI + CLI)
 EnginePK runs round-robin matches between user-supplied Chinese Chess
 UCI/UCCI engines, draws live thinking and evaluation arrows, keeps
 records and statistics. No engine or engine weights are bundled.
EOF
dpkg-deb --root-owner-group --build "$ROOT" "$OUT/enginepk_${VERSION}_${DEB_ARCH}.deb" >/dev/null
echo "Built $OUT/enginepk_${VERSION}_${DEB_ARCH}.deb"

# RPM package (rpmbuild is installed by the release workflow)
if ! command -v rpmbuild >/dev/null 2>&1; then
  echo "rpmbuild is required to build the .rpm package (install the 'rpm' package)" >&2
  exit 1
fi
TOP="$WORK/rpmbuild"
mkdir -p "$TOP/BUILD" "$TOP/RPMS" "$TOP/SOURCES" "$TOP/SPECS" "$TOP/SRPMS"
SPEC="$TOP/SPECS/enginepk.spec"
cat > "$SPEC" <<EOF
%global debug_package %{nil}
%global __os_install_post %{nil}
Name: enginepk
Version: $VERSION
Release: 1
Summary: Chinese Chess engine match runner (native GUI + CLI)
License: MIT
URL: https://github.com/Gumingjie0312/EnginePK
BuildArch: $RPM_ARCH
AutoReqProv: no

%description
EnginePK runs round-robin matches between user-supplied Chinese Chess UCI/UCCI
engines, draws live thinking and evaluation arrows, keeps records and
statistics. No engine or engine weights are bundled.

%install
mkdir -p %{buildroot}
cp -a "$ROOT"/. %{buildroot}/
rm -rf %{buildroot}/DEBIAN

%files
/usr/bin/enginepk
/usr/bin/enginepk-gui
/usr/lib/enginepk
/usr/share/enginepk
/usr/share/doc/enginepk
/usr/share/applications/enginepk.desktop
/usr/share/icons/hicolor/256x256/apps/enginepk.png

%changelog
* $(LC_ALL=C date '+%a %b %d %Y') EnginePK Contributors <noreply@example.com> - $VERSION-1
- EnginePK $VERSION release
EOF
rpmbuild -bb --define "_topdir $TOP" --define "_build_id_links none" "$SPEC" >/dev/null
RPM_FILE="$TOP/RPMS/$RPM_ARCH/enginepk-${VERSION}-1.${RPM_ARCH}.rpm"
if [ ! -f "$RPM_FILE" ]; then
  RPM_FILE="$(find "$TOP/RPMS" -name '*.rpm' -print -quit)"
fi
[ -f "$RPM_FILE" ] || { echo "rpmbuild did not produce an rpm" >&2; exit 1; }
cp "$RPM_FILE" "$OUT/enginepk-${VERSION}-1.${RPM_ARCH}.rpm"
echo "Built $OUT/enginepk-${VERSION}-1.${RPM_ARCH}.rpm"
