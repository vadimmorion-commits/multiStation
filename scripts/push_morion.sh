#!/usr/bin/env bash
# Пуш в remote morion под активным аккаунтом gh (vadimmorion-commits).
# Токен нигде не сохраняется и не печатается.
# Использование: bash scripts/push_morion.sh [ветка|тег] [url]   (по умолчанию master, multiStation)
set -euo pipefail
REF="${1:-master}"
URL="${2:-https://github.com/vadimmorion-commits/multiStation.git}"
T=$(gh auth token -h github.com)
B=$(printf 'x-access-token:%s' "$T" | base64 -w0)
git -c http.sslBackend=openssl -c credential.helper= -c "http.extraheader=Authorization: Basic $B" push "$URL" "$REF"
