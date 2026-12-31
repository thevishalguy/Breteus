#!/usr/bin/env bash
# Boot dist/breteus-amd64.iso in QEMU and use it. smoke-test-qemu.sh [bios | uefi | secure] [memory in MB]; without arguments, BIOS and UEFI.
source "$(dirname "${BASH_SOURCE[0]}")/../build/lib.sh"
[ "${IN_BRETEUS_ENV:-}" = 1 ] || exec "$PROJECT_DIR/build/in-env.sh" bash tests/smoke-test-qemu.sh "$@"
[ -r /dev/kvm ] || die "/dev/kvm is missing: enable virtualization (on WSL2, nestedVirtualization=true in .wslconfig)"
iso=/work/breteus-amd64.iso
[ -e "$iso" ] || iso=$PROJECT_DIR/dist/breteus-amd64.iso
[ -e "$iso" ] || die "build the ISO first"
status=0
for firmware in ${1:-bios uefi}; do
  log "$firmware"
  python3 "$PROJECT_DIR/tests/smoke.py" "$firmware" --iso "$iso" --out "/work/smoke-$firmware" --memory "${2:-2048}" || status=1
done
exit "$status"
