#!/usr/bin/env bash
# 在仓库根目录运行 bash tools/verify-ch04.sh [--exercises]
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p docs/ch04-logs
{
  rustc --version
  cargo --version
  qemu-system-riscv64 --version
  gdb -nx --version
} > docs/ch04-logs/toolchain.log 2>&1
for mode in release debug; do
  make build MODE="$mode" 2>&1 | tee "docs/ch04-logs/build-$mode.log"
  python3 tools/test-ch04.py --mode "$mode"
  if [[ "$mode" == release ]]; then flags=(--release); else flags=(); fi
  (cd os && cargo check "${flags[@]}" && cargo clippy "${flags[@]}" -- -D warnings) 2>&1 | tee "docs/ch04-logs/check-$mode.log"
done
(cd os && cargo fmt -- --check)
(cd user && cargo fmt -- --check && cargo check --bins && cargo clippy --bins -- -D warnings)
if [[ "${1:-}" == --exercises ]]; then
  python3 tools/exercise-ch04.py
fi
printf 'PASS: release/debug runtime, check, clippy, fmt%s\n' " ${1:-}"
