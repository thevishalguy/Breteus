#!/usr/bin/env bash
# Turn the bootstrapped Ubuntu tree into Breteus: overlay, binaries, branding, services, clean-up. Safe to repeat.
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"
[ "${IN_BRETEUS_ENV:-}" = 1 ] || exec "$PROJECT_DIR/build/in-env.sh" build/03-configure-chroot.sh "$@"
ROOT=/work/rootfs
[ -e "$ROOT/.packages-ok" ] || die "run build/02-bootstrap-rootfs.sh first"
for b in android calculator compositor daemon dialog files gamebar greeter installer notepad pkg-installer recorder settings shell taskmgr terminal viewer vpn; do
  [ -x "/work/bin/breteus-$b" ] || die "breteus-$b is not built; run build/01-build-rust.sh"
done

unmount_all() { for m in dev/pts dev sys proc; do if mountpoint -q "$ROOT/$m"; then umount "$ROOT/$m"; fi; done; }
trap unmount_all EXIT
mount -t proc proc "$ROOT/proc"; mount -t sysfs sys "$ROOT/sys"; mount --bind /dev "$ROOT/dev"; mount --bind /dev/pts "$ROOT/dev/pts"
in_root() { chroot "$ROOT" /usr/bin/env -i PATH=/usr/sbin:/usr/bin:/sbin:/bin LANG=C.UTF-8 HOME=/root DEBIAN_FRONTEND=noninteractive "$@"; }

log "Overlay and binaries"
# base-files owns this file; the diversion keeps Breteus' copy through upgrades.
in_root dpkg-divert --quiet --local --no-rename --divert /usr/lib/os-release.ubuntu --add /usr/lib/os-release
# Linux Mint's first settings open its own website.
in_root dpkg-divert --quiet --local --rename --divert /etc/chromium/master_preferences.mint --add /etc/chromium/master_preferences
# The project may sit on a file system without Unix modes, so set them here.
( cd "$PROJECT_DIR/rootfs-overlay" && find . -type f -print0 | while IFS= read -r -d '' f; do install -D -o root -g root -m 644 "$f" "$ROOT/$f"; done )
chmod 755 "$ROOT"/usr/lib/breteus/* "$ROOT"/usr/bin/breteus-*-setup "$ROOT"/usr/local/bin/{chromium,xdg-open} "$ROOT"/etc/grub.d/*breteus* "$ROOT/etc/initramfs-tools/hooks/breteus" "$ROOT"/etc/kernel/*.d/breteus-vboxguest
install -m 755 /work/bin/breteus-* "$ROOT/usr/bin/"
ln -sfn ../usr/lib/os-release "$ROOT/etc/os-release"

log "Branding"
A=$PROJECT_DIR/assets
put() { local d=$1; shift; install -d "$ROOT/$d"; install -m 644 "$@" "$ROOT/$d/"; }
put usr/share/fonts/truetype/breteus "$A"/fonts/*
put usr/share/icons/hicolor/scalable/actions "$A"/icons/*.svg
put usr/share/icons/hicolor/scalable/apps "$A"/branding/icons/*.svg "$A/branding/breteus.svg"
put usr/share/backgrounds/breteus "$A"/wallpapers/*
put usr/share/plymouth/themes/breteus "$A"/branding/plymouth/*
put boot/grub/themes/breteus "$A"/branding/grub/*

log "Launchers"
# Same launcher ids, so these take priority.
install -d "$ROOT/usr/local/share/applications"
# Names that say what the app does. VLC 3 shows video inside its window only through X11; it stays off the internet until asked.
rename() { sed "/^Name\[/d; 0,/^Name=/s/^Name=.*/Name=$2/" "$ROOT/usr/share/applications/$1.desktop" > "$ROOT/usr/local/share/applications/$1.desktop"; }
rename io.bassi.Amberol "Music Player"
rename org.gnome.Loupe "Photo Viewer"
rename org.gnome.Snapshot "Camera"
rename vlc "VLC Media Player"
rename chromium-browser "Chromium"
sed -i 's|^Exec=chromium|Exec=/usr/local/bin/chromium|' "$ROOT/usr/local/share/applications/chromium-browser.desktop"
grep -q '^Exec=/usr/local/bin/chromium %U' "$ROOT/usr/local/share/applications/chromium-browser.desktop" || die "Chromium's launcher changed; adjust the line above"
sed -i 's|^Exec=/usr/bin/vlc|Exec=env QT_QPA_PLATFORM=xcb /usr/bin/vlc --no-qt-privacy-ask --no-metadata-network-access --no-qt-video-autoresize|; s|^TryExec=.*||' "$ROOT/usr/local/share/applications/vlc.desktop"
grep -q '^Exec=env QT' "$ROOT/usr/local/share/applications/vlc.desktop" || die "VLC's launcher changed; adjust the line above"
# Command-line tools that ship launchers nobody needs in the Start menu. They must not open files either: they need a terminal.
for f in labwc vim htop python3.14 gammastep gammastep-indicator org.freedesktop.Xwayland gcr-prompter gcr-viewer Waydroid waydroid.market waydroid.app.install wine; do
  if [ -e "$ROOT/usr/share/applications/$f.desktop" ]; then
    { sed '/^NoDisplay=/d; /^MimeType=/d' "$ROOT/usr/share/applications/$f.desktop" | sed '0,/^\[Desktop Entry\]/s//[Desktop Entry]\nNoDisplay=true/'; } > "$ROOT/usr/local/share/applications/$f.desktop"
  fi
done
in_root update-desktop-database -q
in_root update-mime-database /usr/share/mime
in_root update-desktop-database -q /usr/local/share/applications
in_root gtk-update-icon-cache -qf /usr/share/icons/hicolor
in_root glib-compile-schemas /usr/share/glib-2.0/schemas
in_root fc-cache -f

log "Locale, services, firewall"
echo 'en_US.UTF-8 UTF-8' > "$ROOT/etc/locale.gen"
in_root locale-gen >/dev/null
echo 'LANG=en_US.UTF-8' > "$ROOT/etc/default/locale"
ln -sfn /usr/share/zoneinfo/Etc/UTC "$ROOT/etc/localtime"
in_root ldconfig
in_root systemctl --quiet enable breteus-daemon breteus-live breteus-live-apparmor greetd NetworkManager systemd-resolved systemd-timesyncd ufw bluetooth
in_root systemctl --quiet set-default graphical.target
in_root systemctl --quiet --global disable filter-chain.service
# Moves settings of old Ubuntu desktops and holds up every login; and a cleaner for a cache that stays empty.
in_root systemctl --quiet --global mask user-session-migration.service launchpadlib-cache-clean.timer
# The first line serves no desktop with NetworkManager. The second starts by itself when something needs it. Each costs memory or start-up time.
for s in systemd-networkd.service systemd-networkd.socket systemd-networkd-wait-online.service NetworkManager-wait-online.service e2scrub_reap.service motd-news.timer \
  waydroid-container.service lxc.service lxc-net.service lxc-monitord.service udisks2.service power-profiles-daemon.service wpa_supplicant.service unattended-upgrades.service console-setup.service keyboard-setup.service; do
  if [ -e "$ROOT/usr/lib/systemd/system/$s" ]; then in_root systemctl --quiet disable "$s"; fi
done
# A console login here would flash up before the login screen. Ctrl+Alt+F2 to F6 still start one on demand.
rm -f /work/rootfs/etc/systemd/system/getty.target.wants/getty@tty1.service
# The packaged rules claim to log blocked connections but do not until ufw writes its rules file itself, which it does here.
sed -i 's/^ENABLED=.*/ENABLED=no/' "$ROOT/etc/ufw/ufw.conf"
in_root ufw logging low
grep -q 'ufw-after-logging-input -j LOG' "$ROOT/etc/ufw/user.rules" || die "ufw did not write its logging rules"
sed -i 's/^ENABLED=.*/ENABLED=yes/' "$ROOT/etc/ufw/ufw.conf"
rm -f /work/rootfs/etc/resolv.conf
cp -L /etc/resolv.conf "$ROOT/etc/resolv.conf"
in_root flatpak remote-add --if-not-exists flathub https://dl.flathub.org/repo/flathub.flatpakrepo
ln -sfn /run/systemd/resolve/stub-resolv.conf "$ROOT/etc/resolv.conf"

# Watchers for iPhones and GNOME accounts, neither of which can work without packages that are not here.
rm -f "$ROOT"/usr/share/gvfs/remote-volume-monitors/{afc,goa}.monitor

log "AppArmor profiles"
# Compiling them takes ten seconds of the first start. A kernel with other features than in this file compiles them again by itself.
in_root rm -rf /var/cache/apparmor
in_root mkdir -p /var/cache/apparmor
in_root cp /usr/share/breteus/apparmor-features /run/apparmor-features
in_root apparmor_parser --kernel-features /run/apparmor-features --cache-loc /var/cache/apparmor --write-cache --skip-kernel-load --quiet /etc/apparmor.d
rm -f "$ROOT/run/apparmor-features"

log "Boot splash and initramfs"
in_root update-alternatives --quiet --install /usr/share/plymouth/themes/default.plymouth default.plymouth /usr/share/plymouth/themes/breteus/breteus.plymouth 200
in_root update-alternatives --quiet --set default.plymouth /usr/share/plymouth/themes/breteus/breteus.plymouth
# Graphics drivers in the initramfs let the splash appear early.
printf 'COMPRESS=zstd\nFRAMEBUFFER=y\n' > "$ROOT/etc/initramfs-tools/conf.d/breteus"
kernel=$(in_root sh -c 'ls /boot/vmlinuz-* | sort -V | tail -n 1'); kernel=${kernel#/boot/vmlinuz-}
in_root env BRETEUS_BUILD=1 /etc/kernel/postinst.d/breteus-vboxguest "$kernel"
in_root update-initramfs -c -k "$kernel"
echo "$kernel" > /work/kernel-version

# GStreamer's index of its plug-ins, for every new user. Making it holds up the first recording or video by ten seconds; it is renewed when a plug-in changes.
in_root install -d -m 700 /etc/skel/.cache
in_root install -d /etc/skel/.cache/gstreamer-1.0
in_root rm -f /etc/skel/.cache/gstreamer-1.0/registry.x86_64.bin
in_root GST_REGISTRY_1_0=/etc/skel/.cache/gstreamer-1.0/registry.x86_64.bin gst-inspect-1.0 x264enc >/dev/null

# Otherwise the first boot rebuilds the linker cache and system users for seconds.
in_root /usr/lib/systemd/systemd-update-done

log "Clean-up"
# Full literal paths on purpose: a variable here could one day expand to the wrong tree.
rm -f /work/rootfs/usr/sbin/policy-rc.d /work/rootfs/etc/ssh/ssh_host_* /work/rootfs/var/lib/dbus/machine-id
rm -rf /work/rootfs/var/lib/apt/lists/* /work/rootfs/var/cache/apt/*.bin /work/rootfs/var/log/apt /work/rootfs/var/log/*.log /work/rootfs/root/.cache
: > "$ROOT/etc/machine-id"
in_root dpkg-query -W -f '${db:Status-Status} ${Package} ${Version}\n' | sed -n 's/^installed //p' > /work/packages.manifest
audit=$(in_root dpkg --audit)
[ -z "$audit" ] || die "some packages are not fully configured: $audit"
log "$(wc -l < /work/packages.manifest) packages"
