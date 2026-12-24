#!/usr/bin/env bash
# 產生可直接啟動的 development .app（ad-hoc 簽章、未公證）：
#   dist/ShareScreen.app
set -euo pipefail
cd "$(dirname "$0")/.."
export MACOSX_DEPLOYMENT_TARGET=13.0
if [[ "${SHARESCREEN_STABLE:-0}" == 1 ]]; then
  [[ "${SHARESCREEN_MAC_SIGN_IDENTITY:-}" == "Developer ID Application:"* && "${SHARESCREEN_MAC_SIGN_LOCAL:-0}" != 1 ]] || exit 1
fi
# Do not silently replace a signed development build with an ad-hoc build.
if [[ -z "${SHARESCREEN_MAC_SIGN_IDENTITY:-}" && -d dist/ShareScreen.app ]]; then
  prior="$(codesign -dv --verbose=4 dist/ShareScreen.app 2>&1 || true)"
  if grep -q '^Authority=' <<<"$prior"; then
    echo "上次建置使用固定簽章，請沿用原簽章或執行 bash scripts/build_update.sh。" >&2
    exit 1
  fi
fi
cargo build --locked --release -p sharescreen-core -p sharescreen-macos -p sharescreen-session
cd apps/macos
swift build -c release
BIN="$(swift build -c release --show-bin-path)/ShareScreenApp"
if [[ "$(uname)" != "Darwin" ]]; then
  echo "Only macOS can package .app" >&2
  exit 1
fi
if [[ ! -x "$BIN" ]]; then
  echo "Run swift build in apps/macos first" >&2
  exit 1
fi

APP=../../dist/ShareScreen.app
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$BIN" "$APP/Contents/MacOS/ShareScreenApp"
# Generated from assets/brand by scripts/make_icons.sh.
cp Resources/AppIcon.icns "$APP/Contents/Resources/AppIcon.icns"
if [[ -f ../../dist/ShareScreenSetup-Windows-x64.exe ]]; then
  mkdir -p "$APP/Contents/Resources/Windows"
  cp ../../dist/ShareScreenSetup-Windows-x64.exe "$APP/Contents/Resources/Windows/"
  if [[ -f ../../dist/windows/VERSION.txt ]]; then
    cp ../../dist/windows/VERSION.txt "$APP/Contents/Resources/Windows/"
  fi
fi
(cd ../.. && python3 scripts/collect_licenses.py dist/ShareScreen.app/Contents/Resources/licenses aarch64-apple-darwin)
mkdir -p "$APP/Contents/Resources/licenses/VirtualDisplayKit"
cp ../../vendor/VirtualDisplayKit/LICENSE ../../vendor/VirtualDisplayKit/ATTRIBUTION.md ../../vendor/VirtualDisplayKit/SOURCE.md "$APP/Contents/Resources/licenses/VirtualDisplayKit/"

cat > "$APP/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleIdentifier</key>          <string>dev.sharescreen.app</string>
    <key>CFBundleName</key>                <string>ShareScreen</string>
    <key>CFBundleExecutable</key>          <string>ShareScreenApp</string>
    <key>CFBundlePackageType</key>         <string>APPL</string>
    <key>CFBundleIconFile</key>            <string>AppIcon</string>
    <key>LSMinimumSystemVersion</key>      <string>13.0</string>
    <key>LSUIElement</key>                 <true/><!-- menu bar app -->
    <key>NSLocalNetworkUsageDescription</key><string>尋找並安全連線到已配對的 Windows 電腦，以共享鍵鼠與延伸桌面。</string>
    <key>NSBonjourServices</key><array><string>_sharescreen._tcp</string></array>
    <key>NSHighResolutionCapable</key>     <true/>
</dict>
</plist>
PLIST

python3 - "$APP/Contents/Info.plist" <<'PY'
from pathlib import Path
import os, plistlib, re, sys
version = Path('../../VERSION').read_text().strip()
if not re.fullmatch(r'[0-9]+\.[0-9]+\.[0-9]+', version):
    raise SystemExit('Invalid VERSION')
path = Path(sys.argv[1])
info = plistlib.loads(path.read_bytes())
info['CFBundleShortVersionString'] = version
info['CFBundleVersion'] = version if os.environ.get('SHARESCREEN_STABLE') == '1' else version + '-dev'
# Which commit this is, for the app's settings and diagnostics (BuildLabel.swift).
build = os.environ.get('SHARESCREEN_BUILD_ID', '')
if re.fullmatch(r'[0-9A-Za-z-]{1,64}', build):
    info['ShareScreenBuild'] = build
path.write_bytes(plistlib.dumps(info))
PY

if [[ -n "${SHARESCREEN_MAC_SIGN_IDENTITY:-}" && "${SHARESCREEN_MAC_SIGN_LOCAL:-0}" == 1 ]]; then
  # Local self-signed development identity (scripts/make_dev_identity.sh): a
  # stable designated requirement so macOS keeps privacy grants across builds.
  # No hardened runtime or Apple timestamp; this is not a distributable signature.
  codesign --force --timestamp=none --sign "$SHARESCREEN_MAC_SIGN_IDENTITY" "$APP"
elif [[ -n "${SHARESCREEN_MAC_SIGN_IDENTITY:-}" ]]; then
  codesign --force --options runtime --timestamp --sign "$SHARESCREEN_MAC_SIGN_IDENTITY" "$APP"
else
  codesign --force --sign - "$APP"
fi
codesign --verify --strict "$APP"
echo "產生 development bundle：$(cd ../.. && pwd)/dist/ShareScreen.app"
if [[ -n "${SHARESCREEN_PRIOR_REQUIREMENT:-}" ]]; then
  codesign --verify --strict -R="$SHARESCREEN_PRIOR_REQUIREMENT" "$APP"
  echo "PASS update matches previous designated requirement"
fi
