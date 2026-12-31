#!/usr/bin/env bash
# Shared paths and helpers. Source this; do not execute it.
set -euo pipefail

PROJECT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
SUITE=resolute
MIRROR="${BRETEUS_MIRROR:-http://archive.ubuntu.com/ubuntu}"
# Must be a native Linux filesystem: /mnt/* cannot hold device nodes or ownership.
STATE_DIR="${BRETEUS_STATE_DIR:-/var/lib/breteus-build}"
ENV_ROOT="$STATE_DIR/env"

log() { printf '\033[33m==>\033[0m %s\n' "$*"; }
die() { printf 'error: %s\n' "$*" >&2; exit 1; }
need_root() { [ "$(id -u)" -eq 0 ] || die "run as root"; }
