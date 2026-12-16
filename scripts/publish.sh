#!/usr/bin/env bash
set -euo pipefail
args=()
if [[ "$SHARESCREEN_STABLE" != 1 ]]; then args+=(--prerelease); fi
if [[ "$GITHUB_REF_TYPE" == tag ]]; then
  args+=(--verify-tag)
elif [[ "$(gh api "repos/$GITHUB_REPOSITORY/commits/main" --jq .sha)" != "$GITHUB_SHA" ]]; then
  echo "main changed during release" >&2; exit 1
fi
# Never replace an existing release or attach binaries to a different commit.
if gh release view "$TAG" >/dev/null 2>&1; then echo "Release already exists"; exit 1; fi
if existing=$(gh api "repos/$GITHUB_REPOSITORY/commits/$TAG" --jq .sha 2>/dev/null); then
  test "$existing" = "$GITHUB_SHA"
fi
gh release create "$TAG" --draft --target "$GITHUB_SHA" "${args[@]}" \
  --title "ShareScreen ${TAG#v}" --notes-file release-notes.md \
  dist/ShareScreen-Mac.dmg dist/ShareScreenSetup-Windows-x64.exe dist/SHA256SUMS dist/verification.json
id=$(gh release view "$TAG" --json databaseId --jq .databaseId)
gh api "repos/$GITHUB_REPOSITORY/releases/$id" | python3 scripts/release.py remote
gh release edit "$TAG" --draft=false
test "$(gh api "repos/$GITHUB_REPOSITORY/commits/$TAG" --jq .sha)" = "$GITHUB_SHA"
gh api "repos/$GITHUB_REPOSITORY/releases/tags/$TAG" | python3 scripts/release.py remote
