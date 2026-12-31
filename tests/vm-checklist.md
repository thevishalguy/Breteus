# Virtual machine settings and manual checks

## VirtualBox 7

| Setting | Value |
|---|---|
| Type / version | Linux / Ubuntu (64-bit) |
| Skip unattended installation | On |
| Memory | 2048 MB or more |
| Processors | 1 or more |
| Display > Video memory | 16 MB or more |
| Display > Graphics controller | VMSVGA |
| Display > 3D acceleration | Off |
| System > Enable EFI | Off or on, both work |
| System > TPM, Secure Boot | Off |
| Audio | Host driver: default; controller: Intel HD Audio; output on |
| USB | USB 3.0 (xHCI) |
| Pointing device | USB tablet |
| Network | NAT |
| Disk, if you install | 20 GB or more, SATA |

The same machine from a terminal (Windows: use `VBoxManage.exe` in `C:\Program Files\Oracle\VirtualBox`):

```sh
VBoxManage createvm --name Breteus --ostype Ubuntu_64 --register
VBoxManage modifyvm Breteus --memory 2048 --cpus 1 --vram 32 --graphicscontroller vmsvga --audio-enabled on --audio-out on --audio-controller hda --usb-xhci on --mouse usbtablet --nic1 nat
VBoxManage storagectl Breteus --name SATA --add sata --portcount 2
VBoxManage storageattach Breteus --storagectl SATA --port 0 --device 0 --type dvddrive --medium breteus-amd64.iso
VBoxManage startvm Breteus
```

Without `--portcount` the controller has 30 ports, and Linux spends 10 seconds looking at the empty ones.

Add `--firmware efi` to `modifyvm` for UEFI.

**A green turtle at the bottom of the VirtualBox window** means that Windows itself (WSL2, Docker Desktop or Memory integrity) holds the processor's virtualization, and every virtual machine runs several times slower. Breteus is tuned for that mode too. Without those Windows features VirtualBox shows a blue V and is much faster; turning them off also stops WSL2 and Docker.

## Parallels Desktop (Intel Macs only)

| Setting | Value |
|---|---|
| Install from | Image file, then choose "Ubuntu Linux" if asked |
| Memory / processors | 2048 MB / 1 or more |
| Graphics memory | Automatic; 3D acceleration on |
| Boot order > Advanced | BIOS: EFI 64-bit |
| Tools | After installing to disk: Actions > Install Parallels Tools, then run `breteus-parallels-setup` in Terminal |

M-series Macs cannot start this x86-64 image. See "Apple Silicon" in the README.

## VMware Workstation, Fusion or Player

| Setting | Value |
|---|---|
| Guest system | Linux / Ubuntu 64-bit |
| Memory / processors | 2048 MB / 1 or more |
| Firmware | UEFI or BIOS |
| Display | Accelerate 3D graphics on, 1 GB graphics memory |
| Network / USB | NAT / USB 3.1 |

## QEMU / KVM

```sh
qemu-system-x86_64 -machine q35,accel=kvm -cpu host -smp 1 -m 2048 -device virtio-vga -device qemu-xhci -device usb-tablet -nic user,model=virtio-net-pci -cdrom breteus-amd64.iso
```

For UEFI add `-drive if=pflash,format=raw,readonly=on,file=/usr/share/OVMF/OVMF_CODE_4M.fd`.

## Checks

`tests/smoke-test-qemu.sh`, `tests/install-test-qemu.sh` and `tests/apps-test-qemu.sh` cover the items marked (auto), on one core with 2 GB. Do the rest by hand on each hypervisor and on real hardware.

- [ ] Black screen, then the Breteus splash; no scrolling text (auto)
- [ ] Choose a password, reach the desktop (auto)
- [ ] Super opens Start; typing finds apps, files and settings; `12*7` gives 84
- [ ] Terminal, Settings, Task Manager, Notepad, Files, Voice Recorder, VPN, Camera and Chromium open (auto)
- [ ] Super+G opens the Game Bar; Super+Alt+R records with sound, Super+Alt+Print takes a screenshot (auto)
- [ ] Super+R, Super+D, Super+X, Super+1 to 9, Super+Shift+S (Super+R auto)
- [ ] Drag an app within Home, from Start to Home and to the taskbar; drag files between folders and drives
- [ ] A page loads in Chromium and plays sound
- [ ] Wallpaper and accent colour change at once (auto)
- [ ] Super+L locks; a wrong password is refused (auto)
- [ ] Sleep and wake ends at the lock screen (in QEMU use `-device VGA` and no `qemu-xhci`; see the README)
- [ ] Restart and Shut Down work from Start and from the login screen
- [ ] Settings > Firewall: a rule asks for the password, opens its port and goes again (rule auto); a refused connection appears under *Recently blocked*
- [ ] Super+Tab: choose, add and remove a workspace; its windows move to the one beside it (keys auto)
- [ ] Calculator: `200+10%` gives 220; Programmer shows FF in all bases; Graph Lab plays a slider
- [ ] Installed system: open an `.apk` from f-droid.org; Android sets itself up (1.1 GB), the app installs, opens, and is in Start
- [ ] Alt+F4 closes the window in use; without one it offers to shut down (auto)
- [ ] Installed system: Hibernate turns the computer off, and the next start brings the open apps back (auto on BIOS)
- [ ] Installed system: Switch user, log in as a second person, switch back to the open session (auto on BIOS)
- [ ] Settings > Personalization > Add video: it plays, pauses under a maximized window and on the lock screen
- [ ] `tests/file-types-test.sh`: every file type in the list opens (auto)
- [ ] Settings > Displays: change the resolution, confirm, let one change time out
- [ ] Volume changes in Control Center
- [ ] A USB stick appears in Files and can be ejected
- [ ] `sudo apt update && sudo apt install -y cowsay` works
- [ ] `flatpak install flathub org.gnome.Calculator` works and the app shows in Start (auto)
- [ ] Double-click a downloaded `.deb`: it installs (auto)
- [ ] Terminal: Ctrl+C copies a selection, Ctrl+V pastes (auto), Ctrl+C stops a program
- [ ] Control Center: Performance is accepted (auto), Wi-Fi and Bluetooth open their lists
- [ ] Settings > Date, Time & Location: set the clock by hand, back to automatic, choose a country
- [ ] Task Manager > Performance > Last 30 minutes has a history (auto)
- [ ] Terminal: typed text is white, `ls` output green, `ls /nope` red (auto)
- [ ] Click a finished `.deb`, `.zip` and `.exe` download in Chromium: installs, unpacks, explains
- [ ] A video, a song and a photo open in VLC, Music Player and Photo Viewer (auto, without sound)
- [ ] Right-click an app: pin it to Home, the taskbar and Start, then remove it again
- [ ] Install to disk; the disk starts on BIOS and UEFI (auto)
- [ ] Real webcam: `VBoxManage controlvm NAME webcam attach .1`; Camera shows a picture. Real microphone: `VBoxManage modifyvm NAME --audio-in on`; Voice Recorder's level moves
- [ ] Real hardware: Wi-Fi, Bluetooth, brightness, touchpad, battery, lid close, second monitor
- [ ] `systemctl --failed` lists nothing (auto)
