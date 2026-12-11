#!/usr/bin/env bash
set -euo pipefail

if [ "$#" -ne 1 ]; then
    echo "Usage: $0 NEW_EXPORT_DIRECTORY" >&2
    exit 2
fi
source_dir="$(cd "$(dirname "$0")/.." && pwd)"
destination="$1"
bash "$source_dir/scripts/export-starter.sh" "$destination"
destination="$(cd "$destination" && pwd)"
if [[ -n "$(find "$destination" \( -name target -o -name references -o -name '*.sqlite*' -o -name .env -o -name '.git' \) -print -quit)" ]]; then
    echo "Unexpected files in standalone export" >&2
    exit 1
fi
mkdir -p -- "$source_dir/target"
artifact_dir="$(mktemp -d "$source_dir/target/starter-smoke.XXXXXX")"
(
    cd "$destination"
    cargo check --locked --offline --all-targets --target-dir "$source_dir/target"
    cargo run --locked --offline --target-dir "$source_dir/target" --example theme_gallery -- \
        --snap "$artifact_dir/gallery-dark.png" --tree "$artifact_dir/gallery-dark.json" --scene dark --scale 1
    cargo run --locked --offline --target-dir "$source_dir/target" -- \
        --tree "$artifact_dir/new-chat.json" --scene empty --size 390x900 --scale 1
)
test -s "$artifact_dir/gallery-dark.png"
test -s "$artifact_dir/gallery-dark.json"
rg -q 'empty-chat' "$artifact_dir/new-chat.json"
printf 'Smoke artifacts at %s\n' "$artifact_dir"
