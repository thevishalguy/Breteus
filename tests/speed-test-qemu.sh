#!/usr/bin/env bash
# Measure the live system on one processor core and 2 GB: idle load, memory, and how long apps take to appear. Prints JSON.
source "$(dirname "${BASH_SOURCE[0]}")/../build/lib.sh"
[ "${IN_BRETEUS_ENV:-}" = 1 ] || exec "$PROJECT_DIR/build/in-env.sh" bash tests/speed-test-qemu.sh "$@"
iso=/work/breteus-amd64.iso
[ -e "$iso" ] || iso=$PROJECT_DIR/dist/breteus-amd64.iso
exec python3 "$PROJECT_DIR/tests/speed.py" --iso "$iso" --out /work/speed
