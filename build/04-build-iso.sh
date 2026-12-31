#!/usr/bin/env bash
# Pack the root file system and wrap it in a hybrid BIOS + UEFI ISO.
# --draft compresses lightly and leaves dist/ alone: a quick ISO for the QEMU tests.
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"
[ "${IN_BRETEUS_ENV:-}" = 1 ] || exec "$PROJECT_DIR/build/in-env.sh" build/04-build-iso.sh "$@"
ROOT=/work/rootfs ISO=/work/iso OUT=/work/breteus-amd64.iso
[ -s /work/kernel-version ] || die "run build/03-configure-chroot.sh first"
kernel=$(cat /work/kernel-version)
draft=0 level=15
case ${1:-} in --draft) draft=1 level=2;; '') ;; *) die "usage: 04-build-iso.sh [--draft]";; esac
rm -rf /work/iso
mkdir -p "$ISO"/{live,boot/grub/themes,EFI/BOOT,.disk}

log "SquashFS (zstd)"
# Blocks of 256 KB: every read unpacks a whole block, and 1 MB ones make apps start noticeably slower for a slightly smaller file.
# Level 15 costs a few percent of size against 22 and packs several times faster. The live initramfs sits beside the image.
mksquashfs "$ROOT" "$ISO/live/filesystem.squashfs" -noappend -no-progress -comp zstd -Xcompression-level "$level" -b 256K -wildcards \
  -e 'proc/*' 'sys/*' 'dev/*' 'run/*' 'tmp/*' 'boot/initrd.img*' .bootstrapped .packages-ok 'var/cache/apt/archives/*'
cp "$ROOT/boot/vmlinuz-$kernel" "$ISO/live/vmlinuz"
cp "$ROOT/boot/initrd.img-$kernel" "$ISO/live/initrd.img"
cp /work/packages.manifest "$ISO/live/filesystem.packages"
echo 'Breteus 1.0 amd64' > "$ISO/.disk/info"

log "GRUB"
cp -r "$PROJECT_DIR/assets/branding/grub" "$ISO/boot/grub/themes/breteus"
cp "$PROJECT_DIR/build/grub.cfg" "$ISO/boot/grub/grub.cfg"
cp -r /usr/lib/grub/i386-pc "$ISO/boot/grub/i386-pc"
grub-mkimage -O i386-pc -p /boot/grub -o /work/bios.img biosdisk iso9660 search normal configfile
cat /usr/lib/grub/i386-pc/cdboot.img /work/bios.img > "$ISO/boot/grub/bios.img"
# Canonical's signed shim and GRUB, so firmware with Secure Boot on accepts the medium.
shim=
for f in "$ROOT"/usr/lib/shim/shimx64.efi.signed "$ROOT"/usr/lib/shim/shimx64.efi.signed.latest; do if [ -e "$f" ]; then shim=$f; fi; done
[ -n "$shim" ] || die "signed shim is missing"
cp "$shim" "$ISO/EFI/BOOT/BOOTX64.EFI"
cp "$ROOT/usr/lib/grub/x86_64-efi-signed/gcdx64.efi.signed" "$ISO/EFI/BOOT/grubx64.efi"
cp "$ROOT/usr/lib/shim/mmx64.efi" "$ISO/EFI/BOOT/mmx64.efi"
cp -r "$ROOT/usr/lib/grub/x86_64-efi" "$ISO/boot/grub/x86_64-efi"
rm -f /work/efi.img
truncate -s 8M /work/efi.img
mkfs.vfat -n BRETEUS_EFI /work/efi.img >/dev/null
mmd -i /work/efi.img ::/EFI ::/EFI/BOOT ::/boot ::/boot/grub
mcopy -i /work/efi.img "$ISO"/EFI/BOOT/* ::/EFI/BOOT/
printf 'search --file --set=root /.disk/info\nset prefix=($root)/boot/grub\nconfigfile $prefix/grub.cfg\n' > /work/efi-grub.cfg
mcopy -i /work/efi.img /work/efi-grub.cfg ::/boot/grub/grub.cfg

log "ISO"
rm -f /work/breteus-amd64.iso
xorriso -as mkisofs -quiet -r -J -joliet-long -V BRETEUS -iso-level 3 -o "$OUT" \
  --grub2-mbr /usr/lib/grub/i386-pc/boot_hybrid.img -partition_offset 16 --mbr-force-bootable \
  -append_partition 2 0xef /work/efi.img -appended_part_as_gpt \
  -b boot/grub/bios.img -no-emul-boot -boot-load-size 4 -boot-info-table --grub2-boot-info \
  -eltorito-alt-boot -e '--interval:appended_partition_2:all::' -no-emul-boot "$ISO"
if [ "$draft" = 1 ]; then log "Draft: $(du -h "$OUT" | cut -f1) $OUT"; exit 0; fi
mkdir -p "$PROJECT_DIR/dist"
# Small blocks: WSL's Windows mounts fail with "Cannot allocate memory" on cp's large writes.
cd "$PROJECT_DIR/dist"
dd if="$OUT" of=breteus-amd64.iso.new bs=256K status=none
[ "$(sha256sum < "$OUT")" = "$(sha256sum < breteus-amd64.iso.new)" ] || die "the copy in dist/ differs from the built ISO"
# In one step, so that a virtual machine running from the old file never sees half of each.
mv -f breteus-amd64.iso.new breteus-amd64.iso || die "dist/breteus-amd64.iso is in use, probably by a virtual machine; shut it down and rename dist/breteus-amd64.iso.new"
sha256sum breteus-amd64.iso | tee breteus-amd64.iso.sha256
log "$(du -h --apparent-size breteus-amd64.iso | cut -f1) dist/breteus-amd64.iso"
