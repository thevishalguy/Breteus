#!/usr/bin/env bash
# Unit tests and lints for the Rust workspace, inside the build root.
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"
[ "${IN_BRETEUS_ENV:-}" = 1 ] || exec "$PROJECT_DIR/build/in-env.sh" build/check.sh "$@"
jobs=$(awk '/MemTotal/ { n = int($2 / 1200000); print (n < 1 ? 1 : n) }' /proc/meminfo)
case ${1:-all} in
  test) cargo test --release --workspace --jobs "$jobs";;
  lint) cargo clippy --release --workspace --all-targets --jobs "$jobs" -- -D warnings -A clippy::type-complexity;;
  all) cargo test --release --workspace --jobs "$jobs"; cargo clippy --release --workspace --all-targets --jobs "$jobs" -- -D warnings -A clippy::type-complexity;;
  *) die "usage: check.sh [test | lint]";;
esac
