#!/usr/bin/env bash
# One command from source to dist/breteus-amd64.iso.
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"
usage() { echo "usage: build-all.sh [--clean | --resume] [--arch amd64]"; }
clean=0 arch=amd64
while [ $# -gt 0 ]; do
  case $1 in
    --clean) clean=1;;
    --resume) clean=0;; # the default: finished stages are reused
    --arch) arch=${2:-}; shift;;
    -h|--help) usage; exit 0;;
    *) usage >&2; exit 2;;
  esac
  shift
done
case $arch in
  amd64) ;;
  # An arm64 image needs ports.ubuntu.com, no BIOS stage, no Chrome (Google publishes none) and an arm64 or emulated build root.
  arm64) die "arm64 images are not implemented yet; see 'Apple Silicon' in README.md";;
  *) die "unknown architecture: $arch";;
esac
need_root
for t in unshare chroot curl sha256sum tar; do command -v "$t" >/dev/null || die "missing on this host: $t"; done
free=$(df -Pk "$(dirname "$STATE_DIR")" | awk 'NR == 2 { print int($4 / 1048576) }')
[ "$free" -ge 25 ] || die "$STATE_DIR needs 25 GB free; it has $free GB"
cd "$PROJECT_DIR"
bash build/setup-wsl-env.sh
if [ "$clean" = 1 ]; then
  log "Removing earlier build results (downloads are kept)"
  bash build/in-env.sh rm -rf --one-file-system /work/rootfs /work/target /work/bin /work/iso
fi
bash build/01-build-rust.sh
done_mark=$STATE_DIR/work/rootfs/.packages-ok
if [ ! -e "$done_mark" ] || [ build/packages.list -nt "$done_mark" ]; then bash build/02-bootstrap-rootfs.sh; fi
bash build/03-configure-chroot.sh
bash build/04-build-iso.sh
