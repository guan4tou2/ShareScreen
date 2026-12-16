#!/usr/bin/env bash
# Reuse the previous signing requirement. Fail before packaging if identity has changed.
set -euo pipefail
cd "$(dirname "$0")/.."
export SHARESCREEN_REQUIRE_STABLE_SIGNATURE=1
if [[ -z "${SHARESCREEN_MAC_SIGN_IDENTITY:-}" ]]; then
  export SHARESCREEN_MAC_SIGN_IDENTITY="ShareScreen Local Development"
  export SHARESCREEN_MAC_SIGN_LOCAL=1
fi
export SHARESCREEN_UPDATE_REFERENCE="${SHARESCREEN_UPDATE_REFERENCE:-dist/ShareScreen.app}"
if [[ ! -d "$SHARESCREEN_UPDATE_REFERENCE" ]]; then
  echo "找不到前一版 App，請指定 SHARESCREEN_UPDATE_REFERENCE。" >&2
  exit 1
fi
requirement="$(codesign -dr - "$SHARESCREEN_UPDATE_REFERENCE" 2>&1 | sed -n 's/^designated => //p')"
if [[ -z "$requirement" || "$requirement" == *cdhash* ]]; then
  echo "舊版沒有可沿用的簽章要求，請使用一般建置流程。" >&2
  exit 1
fi
export SHARESCREEN_PRIOR_REQUIREMENT="$requirement"
bash scripts/build_all.sh
