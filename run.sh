#!/usr/bin/env bash
set -euo pipefail

export PATH="$HOME/.cargo/bin:$PATH"
ROOT_DIR="$(cd "$(dirname "$0")" && pwd)"

if ! command -v cargo >/dev/null 2>&1; then
  echo "Error: cargo is required but was not found on PATH." >&2
  exit 1
fi
if ! command -v trunk >/dev/null 2>&1; then
  echo "Error: trunk is required to serve crates/web (install with: cargo install trunk)." >&2
  exit 1
fi

export HOST="127.0.0.1"
export PORT="8000"
export AUDITSENSE_DATA_DIR="$ROOT_DIR/data"
export AUDITSENSE_EMBEDDING_MODEL="${AUDITSENSE_EMBEDDING_MODEL:-all-minilm-l6-v2}"
export FASTEMBED_CACHE_DIR="${FASTEMBED_CACHE_DIR:-$ROOT_DIR/.fastembed_cache}"
export RUST_LOG="${RUST_LOG:-info}"

free_port() {
  local port="$1"
  if command -v lsof >/dev/null 2>&1; then
    local pids
    pids="$(lsof -tiTCP:"$port" -sTCP:LISTEN 2>/dev/null || true)"
    if [[ -n "$pids" ]]; then
      echo "Stopping existing process on port $port (PID: $pids)..."
      for pid in $pids; do
        kill "$pid" 2>/dev/null || true
      done
      sleep 1
      for pid in $pids; do
        if kill -0 "$pid" 2>/dev/null; then
          kill -9 "$pid" 2>/dev/null || true
        fi
      done
    fi
  fi
}

SERVER_PID=""
TRUNK_PID=""

cleanup() {
  if [[ -n "$TRUNK_PID" ]] && kill -0 "$TRUNK_PID" 2>/dev/null; then
    kill "$TRUNK_PID" 2>/dev/null || true
  fi
  if [[ -n "$SERVER_PID" ]] && kill -0 "$SERVER_PID" 2>/dev/null; then
    kill "$SERVER_PID" 2>/dev/null || true
  fi
}
trap cleanup EXIT INT TERM

free_port 8000
free_port 8080

echo "Building AuditSense Rust backend (release)..."
cd "$ROOT_DIR"
cargo build --release -p auditsense-server

echo "Starting AuditSense Rust backend on http://127.0.0.1:8000 (model=$AUDITSENSE_EMBEDDING_MODEL)..."
"$ROOT_DIR/target/release/auditsense-server" &
SERVER_PID=$!

for _ in $(seq 1 60); do
  if curl -fsS "http://127.0.0.1:8000/api/health" >/dev/null 2>&1; then
    break
  fi
  sleep 1
done

echo "Starting AuditSense Leptos WASM frontend on http://127.0.0.1:8080..."
cd "$ROOT_DIR/crates/web"
trunk serve --address 127.0.0.1 --port 8080 &
TRUNK_PID=$!

echo ""
echo "AuditSense 100% Local ISO 27001:2022 Audit App Ready:"
echo "  Frontend UI : http://127.0.0.1:8080"
echo "  Backend API : http://127.0.0.1:8000"
echo "Press Ctrl+C to stop both services."
echo ""

wait
