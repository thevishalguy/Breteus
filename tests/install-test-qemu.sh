#!/usr/bin/env bash
# Install the ISO to a virtual disk and start it on both kinds of firmware. Pass --start-only to reuse the installed disk.
source "$(dirname "${BASH_SOURCE[0]}")/../build/lib.sh"
[ "${IN_BRETEUS_ENV:-}" = 1 ] || exec "$PROJECT_DIR/build/in-env.sh" bash tests/install-test-qemu.sh "$@"
exec python3 "$PROJECT_DIR/tests/install.py" --iso /work/breteus-amd64.iso --out /work/install-test "$@"
