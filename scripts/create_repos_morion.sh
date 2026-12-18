#!/usr/bin/env bash
# Создание репозиториев и пуш под vadimmorion-commits (по инструкции владельца).
# gh auth token --user в этой версии gh возвращает токен активного аккаунта,
# поэтому разово переключаемся и возвращаемся обратно. Токен не печатается.
set -euo pipefail
ORIG=VadymZub
cleanup() { gh auth switch -u "$ORIG" -h github.com >/dev/null 2>&1 || true; }
trap cleanup EXIT

gh auth switch -u vadimmorion-commits -h github.com
gh repo create vadimmorion-commits/multiStation --private 2>&1 | tail -1 || true
gh repo create vadimmorion-commits/multistation-admin --private 2>&1 | tail -1 || true
