#!/usr/bin/env bash
# Install and start apps from every source on the disk that install-test-qemu.sh made. Needs internet access.
source "$(dirname "${BASH_SOURCE[0]}")/../build/lib.sh"
[ "${IN_BRETEUS_ENV:-}" = 1 ] || exec "$PROJECT_DIR/build/in-env.sh" bash tests/apps-test-qemu.sh "$@"
[ -e /work/install-test/disk.qcow2 ] || die "run tests/install-test-qemu.sh first"
exec python3 "$PROJECT_DIR/tests/apps.py" --disk /work/install-test/disk.qcow2 --out /work/apps-test "$@"
