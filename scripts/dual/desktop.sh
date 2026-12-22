#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
source scripts/windows_env.sh
exec python3 -B scripts/dual/desktop.py "$@"
