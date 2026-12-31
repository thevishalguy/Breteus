#!/usr/bin/env bash
# Build stripped release binaries and collect them in /work/bin (inside the build root).
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"
[ "${IN_BRETEUS_ENV:-}" = 1 ] || exec "$PROJECT_DIR/build/in-env.sh" build/01-build-rust.sh "$@"
# gtk4-rs needs well over 1 GB per rustc; one job per 1.2 GB of RAM avoids swapping.
jobs=$(( $(awk '/MemTotal/{print $2}' /proc/meminfo) / 1200000 ))
export CARGO_BUILD_JOBS=$(( jobs < 1 ? 1 : jobs > $(nproc) ? $(nproc) : jobs ))
log "cargo build --release ($CARGO_BUILD_JOBS jobs)"
[ $# -gt 0 ] || set -- --workspace
cargo build --release "$@"
mkdir -p /work/bin
find /work/target/release -maxdepth 1 -type f -executable -name 'breteus-*' -exec cp -u {} /work/bin/ \;
