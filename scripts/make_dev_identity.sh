#!/usr/bin/env bash
# Create a local self-signed code-signing identity in the login keychain so
# development builds keep one designated requirement, and macOS keeps the
# Accessibility / Screen Recording grants between versions.
#
# Run this yourself, once. It does not sign, install or launch anything.
# The identity is for this Mac only: it is not notarized and not distributable.
set -euo pipefail
name="${SHARESCREEN_DEV_IDENTITY_NAME:-ShareScreen Local Development}"
keychain="${SHARESCREEN_DEV_KEYCHAIN:-$HOME/Library/Keychains/login.keychain-db}"

if security find-identity -p codesigning "$keychain" | grep -Fq "\"$name\""; then
  echo "Identity already exists: $name"
else
  work="$(mktemp -d "${TMPDIR:-/private/tmp}/ShareScreen-identity.XXXXXX")"
  trap 'rm -rf "$work"' EXIT
  cat > "$work/openssl.cnf" <<EOF
[req]
distinguished_name = dn
x509_extensions = ext
prompt = no
[dn]
CN = $name
[ext]
basicConstraints = critical,CA:false
keyUsage = critical,digitalSignature
extendedKeyUsage = critical,codeSigning
EOF
  # System LibreSSL writes a PKCS#12 that `security import` accepts directly.
  /usr/bin/openssl req -x509 -newkey rsa:2048 -nodes -days 3650 \
    -config "$work/openssl.cnf" -keyout "$work/key.pem" -out "$work/cert.pem" 2>/dev/null
  transfer="$(/usr/bin/openssl rand -hex 16)"
  /usr/bin/openssl pkcs12 -export -inkey "$work/key.pem" -in "$work/cert.pem" \
    -name "$name" -out "$work/identity.p12" -passout "pass:$transfer"
  # Only codesign may use the key without a further prompt.
  security import "$work/identity.p12" -k "$keychain" -P "$transfer" -T /usr/bin/codesign
  echo "Created identity: $name"
fi

cat <<EOF

Build with the stable local signature:
  SHARESCREEN_MAC_SIGN_IDENTITY="$name" SHARESCREEN_MAC_SIGN_LOCAL=1 bash scripts/build_all.sh

The first build signed with it needs one fresh grant of Accessibility and
Screen Recording (remove the old ShareScreen entries first). Later builds
signed with the same identity keep those grants.
To remove the identity: open Keychain Access, search "$name", delete the
certificate and its private key.
EOF
