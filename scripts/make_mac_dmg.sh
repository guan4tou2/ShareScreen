#!/usr/bin/env bash
# Package the verified app; never installs or changes system permissions.
set -euo pipefail
cd "$(dirname "$0")/.."
app="$(pwd)/dist/ShareScreen.app"
[[ -d "$app" ]] || { echo "Build dist/ShareScreen.app first." >&2; exit 1; }
codesign --verify --strict "$app"
stage="$(mktemp -d "${TMPDIR:-/private/tmp}/ShareScreen-dmg.XXXXXX")"
trap 'rm -rf "$stage"' EXIT
ditto "$app" "$stage/ShareScreen.app"
ln -s /Applications "$stage/應用程式"
cp docs/INSTALL_MAC.txt "$stage/開始使用.txt"
if [[ -f dist/ShareScreenSetup-Windows-x64.exe ]]; then
  mkdir -p "$stage/Windows 安裝程式"
  cp dist/ShareScreenSetup-Windows-x64.exe "$stage/Windows 安裝程式/"
  if [[ -f dist/windows/VERSION.txt ]]; then cp dist/windows/VERSION.txt "$stage/Windows 安裝程式/"; fi
fi
hdiutil create -volname ShareScreen -srcfolder "$stage" -ov -format UDZO dist/ShareScreen-Mac.dmg
hdiutil verify dist/ShareScreen-Mac.dmg
echo "Produced dist/ShareScreen-Mac.dmg. Signing/notarization status follows the app build."
