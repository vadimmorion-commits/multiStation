#!/usr/bin/env bash
# Пуш в remote morion разовым токеном из gh (по инструкции владельца).
# Токен нигде не сохраняется, активный аккаунт gh не меняется.
# Использование: bash scripts/push_morion.sh [ветка|тег]   (по умолчанию master)
set -euo pipefail
REF="${1:-master}"
T=$(gh auth token --user vadimmorion-commits)
B=$(printf 'x-access-token:%s' "$T" | base64 -w0)
git -c credential.helper= -c "http.extraheader=Authorization: Basic $B" push morion "$REF"
