#!/usr/bin/env bash
# Уменьшает vendor/ после `cargo vendor --versioned-dirs vendor`: у крейтов, которые не собираются ни на одной нашей
# платформе (Windows x86_64 MSVC, Linux x86_64, Android), остаётся только Cargo.toml и лицензия. Cargo нужны их
# описания (они есть в Cargo.lock), но не исходники и библиотеки импорта — это около 200 МБ.
# Сумма крейта ("package") не меняется, список сумм файлов пуст.
set -euo pipefail
VENDOR="${1:-$(cd "$(dirname "$0")/.." && pwd)/vendor}"
CRATES=(
  winapi-0.3.9 winapi-i686-pc-windows-gnu-0.4.0 winapi-x86_64-pc-windows-gnu-0.4.0
  windows-sys-0.45.0 windows-targets-0.42.2
  windows_aarch64_gnullvm-0.42.2 windows_aarch64_msvc-0.42.2 windows_i686_gnu-0.42.2 windows_i686_msvc-0.42.2
  windows_x86_64_gnu-0.42.2 windows_x86_64_gnullvm-0.42.2 windows_x86_64_msvc-0.42.2
)
for crate in "${CRATES[@]}"; do
  dir="$VENDOR/$crate"
  [ -d "$dir" ] || { echo "нет $crate" >&2; continue; }
  sum="$(sed -E 's/.*"package":"([0-9a-f]{64})".*/\1/' "$dir/.cargo-checksum.json")"
  [ "${#sum}" = 64 ] || { echo "нет суммы у $crate" >&2; exit 1; }
  find "$dir" -type f ! -name Cargo.toml ! -iname 'license*' ! -name .cargo-checksum.json -delete
  find "$dir" -type d -empty -delete
  mkdir -p "$dir/src"
  : > "$dir/src/lib.rs"
  printf '{"files":{},"package":"%s"}' "$sum" > "$dir/.cargo-checksum.json"
done
