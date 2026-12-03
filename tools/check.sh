#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
cargo fmt --check
cargo clippy -q --all-targets -- -D warnings
cargo test -q
echo "ALLES GRÜN"
