# Shared LLVM-MinGW configuration for packaging and isolated tests.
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
