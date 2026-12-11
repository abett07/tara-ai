#!/usr/bin/env bash
# Run reproducible parallel and coverage tests using synthetic fixtures.
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p target/qa-tools
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-4}"
export CARGO_NET_OFFLINE=true
cargo nextest run --locked --offline --lib --test-threads 4
cargo llvm-cov nextest --locked --offline --lib --test-threads 4 --json --output-path target/qa-tools/coverage.json
cargo llvm-cov report --html --output-dir target/qa-tools/coverage-html
