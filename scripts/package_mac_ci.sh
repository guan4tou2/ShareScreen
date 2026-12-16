#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
image=dist/ShareScreen-Mac.dmg
if [[ "${SHARESCREEN_STABLE:-0}" == 1 ]]; then
  : "${MAC_P12_BASE64:?}" "${MAC_P12_PASSWORD:?}" "${APPLE_API_KEY_BASE64:?}" "${APPLE_KEY_ID:?}" "${APPLE_ISSUER_ID:?}"
  [[ "$APPLE_KEY_ID" =~ ^[A-Za-z0-9]+$ ]]
  stage=$(mktemp -d "$RUNNER_TEMP/ss-sign.XXXXXX")
  chain="$stage/release.keychain-db"
  key="$stage/AuthKey_$APPLE_KEY_ID.p8"
  umask 077
  trap 'security delete-keychain "$chain" || true; rm -f "$stage/app.p12" "$key"' EXIT
  pw=$(openssl rand -hex 32)
  printf '%s' "$MAC_P12_BASE64" | base64 -D >"$stage/app.p12"
  printf '%s' "$APPLE_API_KEY_BASE64" | base64 -D >"$key"
  security create-keychain -p "$pw" "$chain"
  security set-keychain-settings -lut 3600 "$chain"
  security unlock-keychain -p "$pw" "$chain"
  security import "$stage/app.p12" -P "$MAC_P12_PASSWORD" -T /usr/bin/codesign -k "$chain"
  security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$pw" "$chain" >/dev/null
  security list-keychains -d user -s "$chain" "$HOME/Library/Keychains/login.keychain-db"
  identity=$(security find-identity -v -p codesigning "$chain" | awk -F'"' '/"Developer ID Application:/{print $2}')
  [[ -n "$identity" && "$identity" != *$'\n'* ]]
  export SHARESCREEN_MAC_SIGN_IDENTITY="$identity"
  unset MAC_P12_BASE64 MAC_P12_PASSWORD APPLE_API_KEY_BASE64
  umask 022
fi
bash scripts/make_app.sh
bash scripts/make_mac_dmg.sh
if [[ "${SHARESCREEN_STABLE:-0}" == 1 ]]; then
  codesign --timestamp --sign "$identity" "$image"
  xcrun notarytool submit "$image" --key "$key" --key-id "$APPLE_KEY_ID" --issuer "$APPLE_ISSUER_ID" --wait --timeout 20m
  xcrun stapler staple "$image"
  xcrun stapler validate "$image"
  codesign --verify --strict "$image"
  spctl --assess --type open --context context:primary-signature "$image"
fi
SHARESCREEN_WINDOWS_TOOLCHAIN=msvc python3 scripts/check_distribution.py
