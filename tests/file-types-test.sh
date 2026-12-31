#!/usr/bin/env bash
# One genuine file of every type in the list, opened with the finished root file system. Give a folder of real files (sample.EXT) to use them instead of the made ones.
source "$(dirname "${BASH_SOURCE[0]}")/../build/lib.sh"
[ "${IN_BRETEUS_ENV:-}" = 1 ] || exec "$PROJECT_DIR/build/in-env.sh" tests/file-types-test.sh "$@"
[ -x /work/rootfs/usr/bin/breteus-viewer ] || die "run build/build-all.sh first"
PROJECT=/src exec python3 /src/tests/filetypes.py "$@"
