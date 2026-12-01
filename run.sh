#!/usr/bin/env bash
set -euo pipefail

export PATH="$HOME/.cargo/bin:$PATH"
ROOT_DIR="$(cd "$(dirname "$0")" && pwd)"

cd "$ROOT_DIR/crates/web"
trunk build --release

cd "$ROOT_DIR"
cargo run --release -p auditsense-server
