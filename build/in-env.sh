#!/usr/bin/env bash
# Run a command in the isolated Ubuntu build root (project at /src, state at /work).
# Mounts live in a private namespace, so the kernel drops them even after SIGKILL.
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"
need_root
[ -x "$ENV_ROOT/bin/bash" ] || die "build root missing; run build/setup-wsl-env.sh first"
mkdir -p "$ENV_ROOT/src" "$ENV_ROOT/work" "$STATE_DIR/work"
export PROJECT_DIR STATE_DIR ENV_ROOT
exec unshare --mount --pid --fork --kill-child bash -c '
  set -euo pipefail
  mount --make-rprivate /
  mount -t proc proc "$ENV_ROOT/proc"
  mount --rbind /sys "$ENV_ROOT/sys"
  mount --rbind /dev "$ENV_ROOT/dev"
  mount --bind "$PROJECT_DIR" "$ENV_ROOT/src"
  mount --bind "$STATE_DIR/work" "$ENV_ROOT/work"
  cp -L /etc/resolv.conf "$ENV_ROOT/etc/resolv.conf"
  exec chroot "$ENV_ROOT" /usr/bin/env -i HOME=/root TERM="${TERM:-dumb}" LANG=C.UTF-8 \
    PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin \
    IN_BRETEUS_ENV=1 CARGO_HOME=/work/cargo CARGO_TARGET_DIR=/work/target \
    /bin/bash -c "cd /src && exec \"\$@\"" bash "$@"
' bash "$@"
