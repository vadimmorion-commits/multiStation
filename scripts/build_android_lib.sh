#!/usr/bin/env bash
# Сборка libdpp.so для Android (этап A ТЗ docs/plans/android-tz.md).
# Использование: scripts/build_android_lib.sh [aarch64|x86_64|all]
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
if [ -z "${ANDROID_HOME:-}" ]; then
  ANDROID_HOME="$(cygpath -u "${LOCALAPPDATA:-$HOME}")/Android/Sdk" 2>/dev/null || ANDROID_HOME="$HOME/Android/Sdk"
fi
NDK="${ANDROID_NDK_HOME:-}"
if [ -z "$NDK" ]; then
  NDK="$(ls -d "$ANDROID_HOME"/ndk/* 2>/dev/null | sort -V | tail -1)"
fi
[ -x "$NDK/toolchains/llvm/prebuilt/windows-x86_64/bin/clang.exe" ] && HOST_TAG=windows-x86_64
HOST_TAG="${HOST_TAG:-$(ls "$NDK/toolchains/llvm/prebuilt" | head -1)}"
BIN="$NDK/toolchains/llvm/prebuilt/$HOST_TAG/bin"
API=26
WHICH="${1:-all}"

build_one() {
  local arch="$1" triple="$2" cc_triple="$3"
  echo "== $triple"
  export "CC_${triple//-/_}=$BIN/clang.exe"
  export "CFLAGS_${triple//-/_}=--target=${cc_triple}${API}"
  export "AR_${triple//-/_}=$BIN/llvm-ar.exe"
  export "CARGO_TARGET_$(echo "$triple" | tr 'a-z' 'A-Z' | tr '-' '_')_LINKER=$BIN/clang.exe"
  export "CARGO_TARGET_$(echo "$triple" | tr 'a-z' 'A-Z' | tr '-' '_')_RUSTFLAGS=-C link-arg=--target=${cc_triple}${API} -C link-arg=-Wl,-z,max-page-size=16384"
  (cd "$ROOT" && cargo build --release --offline --lib --target "$triple")
}

case "$WHICH" in
  aarch64) build_one aarch64 aarch64-linux-android aarch64-linux-android ;;
  x86_64) build_one x86_64 x86_64-linux-android x86_64-linux-android ;;
  all)
    build_one aarch64 aarch64-linux-android aarch64-linux-android
    build_one x86_64 x86_64-linux-android x86_64-linux-android
    ;;
  *) echo "usage: $0 [aarch64|x86_64|all]" >&2; exit 2 ;;
esac
