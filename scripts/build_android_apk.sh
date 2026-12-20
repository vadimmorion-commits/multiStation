#!/usr/bin/env bash
# Сборка APK (этап F ТЗ docs/plans/android-tz.md).
# Без ключа собирает отладочный APK; с ключом (переменные DPP_ANDROID_KEYSTORE,
# DPP_ANDROID_STORE_PASSWORD (или DPP_ANDROID_KEYSTORE_PASSWORD),
# DPP_ANDROID_KEY_ALIAS (по умолчанию multistation), DPP_ANDROID_KEY_PASSWORD) —
# подписанный release APK и печатает отпечаток сертификата для Signing.kt.
# Использование: scripts/build_android_apk.sh [--debug] [--skip-native]
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
MODE=release
SKIP_NATIVE=0
for arg in "$@"; do
  case "$arg" in
    --debug) MODE=debug ;;
    --skip-native) SKIP_NATIVE=1 ;;
    *) echo "usage: $0 [--debug] [--skip-native]" >&2; exit 2 ;;
  esac
done
if [ -z "${ANDROID_HOME:-}" ]; then
  ANDROID_HOME="$(cygpath -u "${LOCALAPPDATA:-$HOME}")/Android/Sdk" 2>/dev/null || ANDROID_HOME="$HOME/Android/Sdk"
fi
export ANDROID_HOME ANDROID_SDK_ROOT="$ANDROID_HOME"
need_jdk17() {
  [ -z "${JAVA_HOME:-}" ] && return 0
  [ -x "$JAVA_HOME/bin/java" ] || return 0
  local maj
  maj="$("$JAVA_HOME/bin/java" -version 2>&1 | head -1 | sed -E 's/.*version "([0-9]+).*/\1/')"
  [ "${maj:-0}" -ge 17 ] 2>/dev/null || return 0
  return 1
}
if need_jdk17; then
  JDK="$(ls -d "$(cygpath -u "${LOCALAPPDATA:-$HOME}")/Android/jdk17"/*/ 2>/dev/null | head -1 || true)"
  [ -n "$JDK" ] && export JAVA_HOME="$(cygpath -w "$JDK")"
fi
[ "$SKIP_NATIVE" = 1 ] || bash "$ROOT/scripts/build_android_lib.sh" all
cd "$ROOT/android"
if [ "$MODE" = debug ]; then
  ./gradlew --no-daemon assembleDebug
  APK="$ROOT/android/app/build/outputs/apk/debug/app-debug.apk"
else
  ./gradlew --no-daemon assembleRelease
  APK="$ROOT/android/app/build/outputs/apk/release/app-release.apk"
  if [ -z "${DPP_ANDROID_KEYSTORE:-}" ]; then
    echo "warning: DPP_ANDROID_KEYSTORE не задан — release APK не подписан официальным ключом" >&2
  fi
fi
mkdir -p "$ROOT/dist"
VER="$(grep -m1 '^version' "$ROOT/Cargo.toml" | sed -E 's/.*"(.*)".*/\1/')"
OUT="$ROOT/dist/MultiStation-$VER-android.apk"
cp "$APK" "$OUT"
echo "APK: $OUT"
APKSIGNER="$(ls -d "$ANDROID_HOME"/build-tools/*/apksigner.bat 2>/dev/null | sort -V | tail -1)"
if [ -n "$APKSIGNER" ]; then
  "$APKSIGNER" verify --print-certs "$OUT" | grep -i "SHA-256" | head -2 || true
fi
