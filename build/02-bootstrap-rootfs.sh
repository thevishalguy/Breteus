#!/usr/bin/env bash
# debootstrap Ubuntu and install every package in packages.list plus Chromium.
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"
[ "${IN_BRETEUS_ENV:-}" = 1 ] || exec "$PROJECT_DIR/build/in-env.sh" build/02-bootstrap-rootfs.sh "$@"
ROOT=/work/rootfs
APT_CACHE=/work/apt-cache
mkdir -p "$APT_CACHE"

if [ ! -e "$ROOT/.bootstrapped" ]; then
  log "debootstrap $SUITE"
  rm -rf "$ROOT"
  debootstrap --variant=minbase --arch=amd64 --cache-dir="$APT_CACHE" --components=main,restricted,universe,multiverse "$SUITE" "$ROOT" "$MIRROR"
  touch "$ROOT/.bootstrapped"
fi

cleanup() { mount_points umount; }
mount_points() {
  if [ "$1" = mount ]; then
    mount -t proc proc "$ROOT/proc"; mount -t sysfs sys "$ROOT/sys"; mount --bind /dev "$ROOT/dev"; mount --bind /dev/pts "$ROOT/dev/pts"
    mount --bind "$APT_CACHE" "$ROOT/var/cache/apt/archives"
  else
    for m in var/cache/apt/archives dev/pts dev sys proc; do if mountpoint -q "$ROOT/$m"; then umount "$ROOT/$m"; fi; done
  fi
}
mkdir -p "$ROOT/var/cache/apt/archives" "$APT_CACHE/partial"
trap cleanup EXIT
mount_points mount

rm -f "$ROOT/etc/resolv.conf"; cp -L /etc/resolv.conf "$ROOT/etc/resolv.conf"
printf '#!/bin/sh\nexit 101\n' > "$ROOT/usr/sbin/policy-rc.d"; chmod 755 "$ROOT/usr/sbin/policy-rc.d"
rm -f "$ROOT/etc/apt/sources.list"
cat > "$ROOT/etc/apt/sources.list.d/ubuntu.sources" <<S
Types: deb
URIs: http://archive.ubuntu.com/ubuntu
Suites: $SUITE $SUITE-updates $SUITE-backports
Components: main restricted universe multiverse
Signed-By: /usr/share/keyrings/ubuntu-archive-keyring.gpg

Types: deb
URIs: http://security.ubuntu.com/ubuntu
Suites: $SUITE-security
Components: main restricted universe multiverse
Signed-By: /usr/share/keyrings/ubuntu-archive-keyring.gpg
S
# No snapd, and no firmware for hardware Breteus does not target (switches, server NICs, ARM boards).
printf 'Package: snapd\nPin: release *\nPin-Priority: -10\n' > "$ROOT/etc/apt/preferences.d/breteus-no-snap"
cat > "$ROOT/etc/dpkg/dpkg.cfg.d/breteus-excludes" <<'S'
path-exclude=/usr/lib/firmware/mellanox/*
path-exclude=/usr/lib/firmware/netronome/*
path-exclude=/usr/lib/firmware/mrvl/prestera/*
path-exclude=/usr/lib/firmware/qcom/*
path-exclude=/usr/lib/firmware/qed/*
path-exclude=/usr/share/doc/*
path-exclude=/usr/share/gvfs/remote-volume-monitors/afc.monitor
path-exclude=/usr/share/gvfs/remote-volume-monitors/goa.monitor
path-include=/usr/share/doc/*/copyright
path-exclude=/usr/share/locale/*/LC_MESSAGES/*
path-include=/usr/share/locale/en*/LC_MESSAGES/*
S
# Speeds up this disposable copy only; removed again below.
echo force-unsafe-io > "$ROOT/etc/dpkg/dpkg.cfg.d/zz-build-speed"

in_root() { chroot "$ROOT" /usr/bin/env -i PATH=/usr/sbin:/usr/bin:/sbin:/bin LANG=C.UTF-8 HOME=/root DEBIAN_FRONTEND=noninteractive INITRD=No "$@"; }
in_root apt-get update -q

log "Checking package names against $SUITE"
in_root apt-cache pkgnames | sort -u > /work/available
packages=()
missing=0
while IFS= read -r line; do
  case $line in ''|'#'*) continue;; esac
  found=
  IFS='|' read -ra options <<<"$line"
  for o in "${options[@]}"; do o=${o// /}; if grep -qxF "$o" /work/available; then found=$o; break; fi; done
  if [ -n "$found" ]; then packages+=("$found"); else echo "not in $SUITE: $line" >&2; missing=1; fi
done < "$PROJECT_DIR/build/packages.list"
[ "$missing" = 0 ] || die "fix build/packages.list"

log "Installing ${#packages[@]} packages"
in_root apt-get install -qy --no-install-recommends "${packages[@]}"
in_root apt-get full-upgrade -qy --no-install-recommends

log "Chromium"
# Ubuntu's own package needs snap, and Google Chrome may not be passed on in an image. Linux Mint builds Chromium from every
# Chrome release. Its archive may only provide this one package. Only the key with this fingerprint is taken from the key server.
key=302F0738F465C1535761F965A6616109451BBBF2
keys=$(mktemp -d)
curl -fsSL "https://keyserver.ubuntu.com/pks/lookup?op=get&options=mr&search=0x$key" | gpg --homedir "$keys" --quiet --import
gpg --homedir "$keys" --export "$key" > "$ROOT/usr/share/keyrings/linuxmint.gpg"
rm -rf "$keys"
[ -s "$ROOT/usr/share/keyrings/linuxmint.gpg" ] || die "the key server did not send Linux Mint's key $key"
echo "deb [arch=amd64 signed-by=/usr/share/keyrings/linuxmint.gpg] http://packages.linuxmint.com zena upstream" > "$ROOT/etc/apt/sources.list.d/chromium.list"
printf 'Package: *\nPin: origin packages.linuxmint.com\nPin-Priority: -10\n\nPackage: chromium\nPin: origin packages.linuxmint.com\nPin-Priority: 500\n' > "$ROOT/etc/apt/preferences.d/breteus-chromium"
in_root apt-get update -q
in_root apt-get install -qy --no-install-recommends chromium

log "Waydroid"
# The container that Android apps run in. Its archive may only provide its own few packages.
curl -fsSL https://repo.waydro.id/waydroid.gpg -o "$ROOT/usr/share/keyrings/waydroid.gpg"
echo "deb [signed-by=/usr/share/keyrings/waydroid.gpg] https://repo.waydro.id/ $SUITE main" > "$ROOT/etc/apt/sources.list.d/waydroid.list"
printf 'Package: *\nPin: origin repo.waydro.id\nPin-Priority: -10\n\nPackage: waydroid libgbinder libglibutil python3-gbinder\nPin: origin repo.waydro.id\nPin-Priority: 500\n' > "$ROOT/etc/apt/preferences.d/breteus-waydroid"
in_root apt-get update -q
in_root apt-get install -qy --no-install-recommends waydroid

log "Wine"
# Runs Windows programs, 32-bit ones too without Ubuntu's 32-bit packages. The archive may only provide its own packages.
curl -fsSL https://dl.winehq.org/wine-builds/winehq.key | gpg --dearmor --yes -o "$ROOT/usr/share/keyrings/winehq.gpg"
echo "deb [arch=amd64 signed-by=/usr/share/keyrings/winehq.gpg] https://dl.winehq.org/wine-builds/ubuntu/ $SUITE main" > "$ROOT/etc/apt/sources.list.d/winehq.list"
printf 'Package: *\nPin: origin dl.winehq.org\nPin-Priority: -10\n\nPackage: winehq-stable wine-stable\nPin: origin dl.winehq.org\nPin-Priority: 500\n' > "$ROOT/etc/apt/preferences.d/breteus-wine"
in_root apt-get update -q
in_root apt-get install -qy --no-install-recommends winehq-stable
# Two settings for every new Windows folder. Without the first, Wine offers itself for text files, pictures and web pages.
# The second is a registry folder that Windows always has; installers made with Squirrel (Discord, Slack, GitHub Desktop) crash without it.
inf=$ROOT/opt/wine-stable/share/wine/wine.inf
for line in 'HKCU,Software\Wine\FileOpenAssociations,"Enable",2,"N"' 'HKCU,Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\TrayNotify,,16'; do
  grep -qxF "$line" "$inf" || sed -i "0,/^HKCU,Software\\\\Wine\\\\Debug,/s//${line//\\/\\\\}\n&/" "$inf"
  grep -qxF "$line" "$inf" || die "wine.inf changed; adjust the lines above"
done
# Debug information is 900 of its 1,500 MB, and every user's Windows folder gets a copy.
find "$ROOT/opt/wine-stable/lib/wine" -path '*-windows/*' -type f ! -name '*.msstyles' -print0 | xargs -0 -r -n 40 -P "$(nproc)" strip --strip-debug
# .NET and web pages inside programs. Wine asks for exactly these versions, and would download them for every user.
addon() {
  local dir=$ROOT/opt/wine-stable/share/wine/$1 file=$APT_CACHE/${2##*/}
  grep -qF "$4" "$ROOT/opt/wine-stable/lib/wine/x86_64-windows/appwiz.cpl" || die "this Wine wants another version of $1 than $4; adjust the lines below"
  echo "$3  $file" | sha256sum --quiet -c - 2>/dev/null || curl -fsSL "https://dl.winehq.org/wine/$2" -o "$file"
  echo "$3  $file" | sha256sum --quiet -c -
  mkdir -p "$dir"
  tar -xJf "$file" --no-same-owner -C "$dir"
}
addon mono wine-mono/10.4.1/wine-mono-10.4.1-x86.tar.xz a16606ef0724202e6a6848ece6e0cbba64d11e2f11aefe744af1d93c6d9f99bb 10.4.1
addon gecko wine-gecko/2.47.4/wine-gecko-2.47.4-x86.tar.xz 2cfc8d5c948602e21eff8a78613e1826f2d033df9672cace87fed56e8310afb6 2.47.4
addon gecko wine-gecko/2.47.4/wine-gecko-2.47.4-x86_64.tar.xz fd88fc7e537d058d7a8abf0c1ebc90c574892a466de86706a26d254710a82814 2.47.4

rm -f "$ROOT/etc/dpkg/dpkg.cfg.d/zz-build-speed"
touch "$ROOT/.packages-ok"
log "Root filesystem: $(du -sh --exclude=proc --exclude=sys --exclude=dev --exclude=archives "$ROOT" | cut -f1)"
