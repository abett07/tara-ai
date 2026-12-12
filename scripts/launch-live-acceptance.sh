#!/usr/bin/env bash
# An owner-attended, isolated workspace. No sign-in is triggered by this script.
set -euo pipefail
cd -- "$(dirname -- "$0")/.."
umask 077
binary="${1:-$PWD/target/core-qa/tara-core-final}"
if [[ ! -x "$binary" ]]; then
  printf '%s\n' 'Build or supply the verified native executable first.' >&2
  exit 1
fi
root="$PWD/target/live-account-acceptance"
install -d -m 700 "$root"
# Keep this workspace across launches to test restart/session recovery.
# No normal workspace, API-key fallback, or test credential stub is used.
unset STILLROOM_API_KEY STILLROOM_API_BASE_URL OPENAI_API_KEY
export STILLROOM_DB_PATH="$root/workspace.sqlite3"
export STILLROOM_CREDENTIAL_DIR="$root/credentials"
exec "$binary"
