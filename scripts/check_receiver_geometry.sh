#!/usr/bin/env bash
# Host tests for the Windows native helpers that build without Windows headers. They run
# under AddressSanitizer and UndefinedBehaviorSanitizer when the compiler supports them
# (0.15 Task 6.1); set SHARESCREEN_SANITIZE=0 to build them plainly.
set -euo pipefail
cd "$(dirname "$0")/.."
task_geometry_dir="$(mktemp -d "${TMPDIR:-/private/tmp}/ShareScreen-geometry.XXXXXX")"
trap 'rm -rf "$task_geometry_dir"' EXIT
cxx="${SHARESCREEN_HOST_CXX:-c++}"
flags=(-std=c++17 -Wall -Wextra -Werror -g)
if [[ "${SHARESCREEN_SANITIZE:-1}" != 0 ]] \
  && echo 'int main(){}' | "$cxx" -x c++ -fsanitize=address,undefined - -o "$task_geometry_dir/probe" 2>/dev/null; then
  flags+=(-fsanitize=address,undefined -fno-sanitize-recover=all -fno-omit-frame-pointer)
  echo "C++ host tests: AddressSanitizer + UndefinedBehaviorSanitizer"
fi
export ASAN_OPTIONS="${ASAN_OPTIONS:-detect_leaks=0:abort_on_error=1}"
export UBSAN_OPTIONS="${UBSAN_OPTIONS:-print_stacktrace=1:halt_on_error=1}"
for test in aspect_fit cursor_overlay edge_route covered_window receiver_policy share_policy manager_layout; do
  "$cxx" "${flags[@]}" "crates/sharescreen-windows/native/tests/$test.cpp" -o "$task_geometry_dir/$test"
  "$task_geometry_dir/$test"
done
