#!/usr/bin/env bash
# Create the Ubuntu 26.04 build root. Works from any WSL2 distro or Linux host as root;
# installs nothing into the host itself. Safe to re-run.
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"
need_root
for t in curl tar unshare chroot sha256sum; do command -v "$t" >/dev/null || die "host is missing: $t"; done
[ "$(df --output=avail -k "$(dirname "$STATE_DIR")" | tail -1)" -gt 26214400 ] || die "need 25 GB free for $STATE_DIR"

if [ ! -e "$ENV_ROOT/.base-ok" ]; then
  log "Fetching Ubuntu base"
  base=https://cdimage.ubuntu.com/ubuntu-base/releases/26.04/release
  tarball=ubuntu-base-26.04.1-base-amd64.tar.gz
  mkdir -p "$STATE_DIR/dl" "$ENV_ROOT"
  curl -fsSL "$base/SHA256SUMS" -o "$STATE_DIR/dl/SHA256SUMS"
  curl -fsSL "$base/$tarball" -o "$STATE_DIR/dl/$tarball"
  (cd "$STATE_DIR/dl" && grep -F "$tarball" SHA256SUMS | sha256sum -c -)
  tar -xpf "$STATE_DIR/dl/$tarball" -C "$ENV_ROOT" --numeric-owner
  touch "$ENV_ROOT/.base-ok"
fi

log "Installing build dependencies"
"$PROJECT_DIR/build/in-env.sh" bash -euc '
  export DEBIAN_FRONTEND=noninteractive
  echo force-unsafe-io > /etc/dpkg/dpkg.cfg.d/unsafe-io   # disposable root, speed over durability
  printf "#!/bin/sh\nexit 101\n" > /usr/sbin/policy-rc.d; chmod +x /usr/sbin/policy-rc.d
  apt-get update -q
  apt-get install -qy --no-install-recommends \
    gnupg build-essential pkg-config cargo rustc rust-clippy rustfmt ca-certificates curl git \
    libgtk-4-dev libgtk4-layer-shell-dev libvte-2.91-gtk4-dev libgtksourceview-5-dev libpam0g-dev \
    libgstreamer1.0-dev libgstreamer-plugins-base1.0-dev \
    debootstrap squashfs-tools xorriso grub-common grub-pc-bin grub-efi-amd64-bin mtools dosfstools zstd \
    qemu-system-x86 qemu-utils ovmf librsvg2-bin imagemagick python3 socat
'
log "Build root ready: $ENV_ROOT"
