#!/usr/bin/env bash
# Проверка APK перед выпуском (docs/plans/mlai-work-pool-2026-12-23.md, А5).
# Проверяет SHA-256 сертификата подписи, versionName = версия Cargo.toml,
# minSdk и согласие отпечатка с Signing.kt.
# Использование: scripts/verify_android_apk.sh [--allow-unofficial] [путь к APK]
#   --allow-unofficial  неофициальная (отладочная) подпись — предупреждение, а не
#                       ошибка; в выпуск идёт только APK с официальным отпечатком.
# Без пути проверяется dist/MultiStation-<версия>-android.apk.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
OFFICIAL_SHA256="0ce4fd246ee0b857d8dae5cf26c4a348e7686fadcc15d4434a5ddf5cc8924250"
EXPECTED_MIN_SDK=26
ALLOW_UNOFFICIAL=0
APK=""
for arg in "$@"; do
  case "$arg" in
    --allow-unofficial) ALLOW_UNOFFICIAL=1 ;;
    -h|--help) echo "usage: $0 [--allow-unofficial] [apk]"; exit 0 ;;
    -*) echo "usage: $0 [--allow-unofficial] [apk]" >&2; exit 2 ;;
    *) APK="$arg" ;;
  esac
done
if [ -z "${ANDROID_HOME:-}" ]; then
  ANDROID_HOME="$(cygpath -u "${LOCALAPPDATA:-$HOME}")/Android/Sdk" 2>/dev/null || ANDROID_HOME="$HOME/Android/Sdk"
fi
VER="$(grep -m1 '^version' "$ROOT/Cargo.toml" | sed -E 's/.*"(.*)".*/\1/')"
[ -n "$APK" ] || APK="$ROOT/dist/MultiStation-$VER-android.apk"
[ -f "$APK" ] || { echo "APK не найден: $APK" >&2; exit 2; }

find_tool() {
  local name="$1" dir ext
  while IFS= read -r dir; do
    for ext in "" ".exe" ".bat"; do
      if [ -f "$dir/$name$ext" ]; then
        echo "$dir/$name$ext"
        return 0
      fi
    done
  done < <(ls -d "$ANDROID_HOME"/build-tools/* 2>/dev/null | sort -V -r)
  return 1
}
APKSIGNER="$(find_tool apksigner)" || { echo "нет apksigner в $ANDROID_HOME/build-tools" >&2; exit 2; }
AAPT2="$(find_tool aapt2)" || { echo "нет aapt2 в $ANDROID_HOME/build-tools" >&2; exit 2; }

FAIL=0
ok()   { echo "ok:   $*"; }
fail() { echo "FAIL: $*"; FAIL=$((FAIL + 1)); }
warn() { echo "warn: $*"; }

echo "APK: $APK"

# 1. Подпись сертификатом.
SIG="$("$APKSIGNER" verify --print-certs "$APK" 2>/dev/null \
  | grep -i 'certificate SHA-256 digest' | head -1 \
  | sed -E 's/.*digest: *//' | tr -d '\r' | tr 'A-F' 'a-f' || true)"
if [ -z "$SIG" ]; then
  fail "подпись: APK не подписан или подпись не проверяется (apksigner verify не прошёл)"
elif [ "$SIG" = "$OFFICIAL_SHA256" ]; then
  ok "подпись: SHA-256 $SIG (официальный ключ)"
elif [ "$ALLOW_UNOFFICIAL" = 1 ]; then
  warn "подпись: SHA-256 $SIG — не официальный ключ (допустимо только для отладочной сборки)"
else
  fail "подпись: SHA-256 $SIG не совпадает с официальным $OFFICIAL_SHA256"
fi

# Приложение показывает баннер по отпечатку из Signing.kt — он должен совпадать с проверяемым.
SIGNING_KT="$ROOT/android/app/src/main/kotlin/com/dpp/multistation/Signing.kt"
KT_SHA="$(grep -m1 'OFFICIAL_CERT_SHA256' "$SIGNING_KT" | sed -E 's/.*"([0-9a-fA-F]+)".*/\1/' | tr 'A-F' 'a-f' || true)"
if [ "$KT_SHA" = "$OFFICIAL_SHA256" ]; then
  ok "Signing.kt: OFFICIAL_CERT_SHA256 совпадает с проверяемым отпечатком"
else
  fail "Signing.kt: OFFICIAL_CERT_SHA256='$KT_SHA' не совпадает с $OFFICIAL_SHA256"
fi

# 2. versionName и minSdk из манифеста APK.
BADGING="$("$AAPT2" dump badging "$APK" 2>/dev/null | tr -d '\r' || true)"
VNAME="$(printf '%s\n' "$BADGING" | sed -nE "s/^package:.*versionName='([^']*)'.*/\1/p" | head -1)"
if [ "$VNAME" = "$VER" ]; then
  ok "versionName: $VNAME (= версия Cargo.toml)"
else
  fail "versionName: '${VNAME:-<нет>}' не совпадает с версией Cargo.toml '$VER'"
fi
MINSDK="$(printf '%s\n' "$BADGING" | sed -nE "s/^(minSdkVersion|sdkVersion):'([0-9]+)'.*/\2/p" | head -1)"
if [ "$MINSDK" = "$EXPECTED_MIN_SDK" ]; then
  ok "minSdk: $MINSDK"
else
  fail "minSdk: '${MINSDK:-<нет>}' не совпадает с ожидаемым $EXPECTED_MIN_SDK"
fi

if [ "$FAIL" -gt 0 ]; then
  echo "ИТОГ: ошибок $FAIL"
  exit 1
fi
echo "ИТОГ: проверки пройдены"
