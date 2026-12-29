#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
task_geometry_dir="$(mktemp -d "${TMPDIR:-/private/tmp}/ShareScreen-geometry.XXXXXX")"
trap 'rm -rf "$task_geometry_dir"' EXIT
"${SHARESCREEN_HOST_CXX:-c++}" -std=c++17 -Wall -Wextra -Werror \
  crates/sharescreen-windows/native/tests/aspect_fit.cpp -o "$task_geometry_dir/check"
"$task_geometry_dir/check"
"${SHARESCREEN_HOST_CXX:-c++}" -std=c++17 -Wall -Wextra -Werror \
  crates/sharescreen-windows/native/tests/cursor_overlay.cpp -o "$task_geometry_dir/cursor"
"$task_geometry_dir/cursor"
"${SHARESCREEN_HOST_CXX:-c++}" -std=c++17 -Wall -Wextra -Werror \
  crates/sharescreen-windows/native/tests/edge_route.cpp -o "$task_geometry_dir/edge"
"$task_geometry_dir/edge"
"${SHARESCREEN_HOST_CXX:-c++}" -std=c++17 -Wall -Wextra -Werror \
  crates/sharescreen-windows/native/tests/covered_window.cpp -o "$task_geometry_dir/covered"
"$task_geometry_dir/covered"
"${SHARESCREEN_HOST_CXX:-c++}" -std=c++17 -Wall -Wextra -Werror \
  crates/sharescreen-windows/native/tests/receiver_policy.cpp -o "$task_geometry_dir/receiver_policy"
"$task_geometry_dir/receiver_policy"
"${SHARESCREEN_HOST_CXX:-c++}" -std=c++17 -Wall -Wextra -Werror \
  crates/sharescreen-windows/native/tests/share_policy.cpp -o "$task_geometry_dir/share_policy"
"$task_geometry_dir/share_policy"
"${SHARESCREEN_HOST_CXX:-c++}" -std=c++17 -Wall -Wextra -Werror \
  crates/sharescreen-windows/native/tests/manager_layout.cpp -o "$task_geometry_dir/manager_layout"
"$task_geometry_dir/manager_layout"
