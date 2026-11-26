#!/usr/bin/env bash
# Build a Windows x64 development executable with a caller-provided LLVM-MinGW.
set -euo pipefail
cd "$(dirname "$0")/.."
toolchain="${SHARESCREEN_LLVM_MINGW:-$HOME/Library/Caches/ShareScreen/toolchains/llvm-mingw-20261006-ucrt-macos-universal}"
if [[ ! -x "$toolchain/bin/x86_64-w64-mingw32-clang" ]]; then
  echo "LLVM-MinGW is unavailable at $toolchain; run scripts/build_all.sh for download details or set SHARESCREEN_LLVM_MINGW." >&2
  exit 1
fi
export PATH="$toolchain/bin:$PATH"
export SHARESCREEN_LLVM_MINGW_LIB_DIR="$toolchain/x86_64-w64-mingw32/lib"
export CARGO_TARGET_X86_64_PC_WINDOWS_GNULLVM_LINKER="$toolchain/bin/x86_64-w64-mingw32-clang"
export CARGO_TARGET_X86_64_PC_WINDOWS_GNULLVM_RUSTFLAGS="-C target-feature=+crt-static"
export CXX_x86_64_pc_windows_gnullvm="$toolchain/bin/x86_64-w64-mingw32-clang++"
export CC_x86_64_pc_windows_gnullvm="$toolchain/bin/x86_64-w64-mingw32-clang"
export AR_x86_64_pc_windows_gnullvm="$toolchain/bin/llvm-ar"
cargo build --locked --release -p sharescreen-windows --bin sharescreen-windows --target x86_64-pc-windows-gnullvm
mkdir -p dist/windows
cp target/x86_64-pc-windows-gnullvm/release/sharescreen-windows.exe dist/windows/ShareScreenAgent.exe
cp "$toolchain/x86_64-w64-mingw32/bin/libunwind.dll" dist/windows/libunwind.dll
mkdir -p dist/windows/licenses
cp "$toolchain/LICENSE.TXT" dist/windows/licenses/LLVM-MinGW-LICENSE.txt
cp "$toolchain/x86_64-w64-mingw32/share/mingw32/COPYING.MinGW-w64-runtime.txt" dist/windows/licenses/MinGW-runtime-COPYING.txt
python3 scripts/collect_licenses.py dist/windows/licenses x86_64-pc-windows-gnullvm
cp docs/QUICK_START.md docs/CONNECTION_DETECTION.md docs/HARDWARE_ACCEPTANCE.md docs/PAIRING.md docs/INSTALLATION.md dist/windows/
cp VERSION dist/windows/VERSION.txt
python3 scripts/check_windows_imports.py "$toolchain/bin/llvm-objdump" dist/windows/ShareScreenAgent.exe
rm -f dist/ShareScreenAgent-Windows-x64.zip
(cd dist/windows && zip -qr ../ShareScreenAgent-Windows-x64.zip ShareScreenAgent.exe libunwind.dll VERSION.txt licenses QUICK_START.md CONNECTION_DETECTION.md HARDWARE_ACCEPTANCE.md PAIRING.md INSTALLATION.md)
echo "Produced dist/ShareScreenAgent-Windows-x64.zip (EXE + required runtime + notices). Windows execution remains a hardware acceptance step."
# Embed only the packaged public program files, and link the installer runtime statically.
export SHARESCREEN_SETUP_PAYLOAD="$(pwd)/dist/windows"
cargo rustc --locked --release -p sharescreen-windows --bin sharescreen-setup --target x86_64-pc-windows-gnullvm -- -C link-arg=-static
cp target/x86_64-pc-windows-gnullvm/release/sharescreen-setup.exe dist/ShareScreenSetup-Windows-x64.exe

python3 scripts/check_windows_imports.py "$toolchain/bin/llvm-objdump" dist/ShareScreenSetup-Windows-x64.exe
echo "Produced dist/ShareScreenSetup-Windows-x64.exe (standalone development installer)."
