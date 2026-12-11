#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
cargo fmt --check
cargo check --locked --offline --all-targets
cargo clippy --locked --offline --all-targets -- -D warnings
cargo test --locked --offline
rune check --pins-only
bin=$(sed -n 's/^name = "\([^"]*\)"$/\1/p' Cargo.toml | head -1)
cargo build --locked --offline --bin "$bin"
python3 scripts/qa-frontend.py --binary "target/debug/$bin" "$@"
