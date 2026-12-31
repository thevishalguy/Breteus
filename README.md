# Breteus

A custom based OS built by me. It took more than 3 months for building

**[Download the Breteus ISO](https://github.com/thevishalguy/Breteus/releases/latest/download/breteus-amd64.iso)** (1.83 GB) · [Release notes and checksum](https://github.com/thevishalguy/Breteus/releases/latest)

A desktop operating system on Ubuntu 26.04 LTS (amd64). The shell, login screen, lock screen, settings, terminal, file manager, notepad, task manager, installer and system dialogs are Rust programs in `crates/`. The result is one ISO that starts on BIOS and UEFI computers, in virtual machines and from USB sticks.

What was measured and tested is in [dist/BUILD_REPORT.md](dist/BUILD_REPORT.md). Per-hypervisor settings and a manual test list are in [tests/vm-checklist.md](tests/vm-checklist.md).

**Needs** a 64-bit PC or virtual machine with 1 processor core and 2 GB of memory, and 20 GB of disk to install. More memory helps when many browser tabs are open.

## Start it

1. Start the ISO in a virtual machine, or write it to a USB stick (below).
2. The login screen asks you to **choose a password** for the user `breteus`. There is no default password. The live system forgets it, and everything else, when it shuts down.
3. To keep Breteus, open Start and choose **Install Breteus**.

The installer **erases the whole disk you pick**. It cannot share a disk with Windows or another system, and it does not encrypt the disk.

### Boot menu

Breteus starts without showing a menu. To see it, press **Esc** during the first second. On BIOS computers, holding **Shift** also works; UEFI firmware does not report Shift.

| Entry | Use |
|---|---|
| Boot Breteus | Normal start |
| Install Breteus to Disk | Opens the installer after login |
| Safe Graphics Mode | No graphics driver, everything drawn by the processor |
| Recovery Shell | Root shell without a password. Anyone at the keyboard can use it, as on any computer with an unencrypted disk |

### USB stick (4 GB or larger, will be erased)

- **Rufus**: choose the ISO, keep the defaults, and pick **Write in DD Image mode** when asked.
- **balenaEtcher**: choose the ISO, choose the stick, Flash.
- **Linux**: `sudo dd if=breteus-amd64.iso of=/dev/sdX bs=4M conv=fsync status=progress`

### Secure Boot

The ISO and installed systems use Canonical's signed shim, GRUB and kernel. Drivers that are built on your computer (NVIDIA through DKMS, VirtualBox, Parallels Tools) need their own key enrolled, or Secure Boot off.

### Apple Silicon

The ISO is for x86-64. Parallels on an M-series Mac only runs arm64 systems, so it cannot start this image. `build-all.sh --arch arm64` stops with an explanation: that image would need Ubuntu's ports archive, no BIOS stage and another source for Chromium.

## Keys

| Keys | Action |
|---|---|
| Super, or Super+Space | Start and search (apps, files, settings, sums; otherwise a web search in Chromium) |
| Super+L | Lock |
| Super+R | Run: an app, folder, command or web address. Windows names such as `cmd`, `control` and `diskmgmt.msc` work too |
| Super+E / I / Enter | Files / Settings / Terminal |
| Super+A / N / K / P | Control Center / notifications / Bluetooth / displays |
| Super+X, or right-click Start | Quick links to settings, tools and power |
| Super+D / M / Shift+M | Show the desktop and back / minimize all / restore all |
| Super+1…9 | First to ninth app on the taskbar |
| Super+arrow keys | Snap left or right, maximize, minimize; with Shift, move to the other monitor |
| Super+Tab | Show the workspaces: choose, add (**+**) or remove (**×** or Delete) one |
| Ctrl+Super+left, right, 1…9 | Change workspace; Super+Shift+1…9 sends the window there |
| Ctrl+Super+D / F4 | New workspace / remove this one; its windows move to the one beside it |
| Alt+F4 | Close the window. Without one: shut down, restart, sleep, hibernate, switch user, log out |
| Alt+Tab, Alt+Space | Switch, window menu |
| Print / Super+Shift+S | Screenshot of the screen / of an area, into Pictures and onto the clipboard |
| Super+G | Game Bar: record the screen, screenshots, performance |
| Super+Alt+R / Super+Alt+Print / Super+Alt+M | Start or stop recording / screenshot / mute the microphone, without opening the Game Bar |
| Super+plus, minus, Esc | Magnifier |
| Ctrl+Q | Quit the whole app (closing a window closes only that window) |
| Ctrl+Shift+Esc | Task Manager |
| Ctrl+Alt+Esc | Force Quit |

Right-click any app (in Start, its search results, the taskbar or Home) to pin it to **Home**, the **taskbar** or **Start**, or to remove it from there. You can also drag an app: from Start or the taskbar to Home, from Home to the taskbar, or to a new place in the row. Right-click empty space on Home to pin from a list.

### Mouse

- Home: double-click opens; Delete unpins the marked app. Dropping a file on an app, on Home or the taskbar, opens it there.
- Taskbar: middle-click opens another window, pointing lists the open windows, the thin button at the right end shows the desktop.
- Files: drag one or several items to a folder, to the list on the left, to a drive or to the trash. They move within a drive and are copied to another one; hold Ctrl **before** dragging to copy. Middle-click a folder for a new window, Ctrl+wheel changes the size, and the side buttons go back and forward.
- Terminal: Ctrl+wheel changes the text size, and a dropped file pastes its path.

Settings > Keyboard & Pointer has a macOS layout that adds Super+Q, W, M, Tab and Ctrl+Super+F.

## Included apps

Chromium (web browser), VLC Media Player (video), Music Player (Amberol), Photo Viewer (Loupe), Camera (Snapshot), Voice Recorder, Game Bar, VPN, Files, Terminal, Notepad, File Viewer, Calculator, Android, Fonts, Task Manager and Settings. All but Chromium, VLC and Fonts are written in Rust; Android's window is, the container behind it (Waydroid) is not. They open their file types by default; change that in Settings > Apps & Startup.

- **Chromium** is the browser that Google Chrome is made from, in the package of Linux Mint, and gets its security updates automatically. Google does not allow others to pass Chrome on, so it is not in the image. Chromium has no Widevine: Netflix, Spotify and other services with copy protection do not play in it. For those, install Chrome from [google.com/chrome](https://www.google.com/chrome/) (the 64-bit `.deb`).
- **Voice Recorder** saves WAV files in Music/Recordings.
- **Camera** asks once for permission. In VirtualBox a camera needs the Extension Pack and Devices > Webcams.
- **VPN** runs WireGuard connections. It needs a configuration file from a VPN provider, a company or your own server; Breteus does not include a VPN service.
- **Task Manager** > Performance > *Last 30 minutes* shows the load since before it was opened, with the busiest processes, and saves it as CSV. The figures are kept in memory and end with a restart.
- **Files** > Computer lists every drive and how full it is.
- **File Viewer** opens everything that no other app does; see [File types](#file-types).

## Calculator

Start > Calculator, or `calc` in the Run box (Super+R). Alt+1 to 5 changes the mode:

| Mode | What it does |
|---|---|
| Normal | Sums with brackets and the right order, percent (200 + 10% = 220), memory and history. The result shows while you type |
| Scientific | Trigonometry in degrees, radians or gradians, logarithms, powers and roots, factorials, nCr and nPr, statistics, Σ, ∏ and ∫. *2nd* shows the inverse functions |
| Programmer | HEX, DEC, OCT and BIN at once, 8 to 64 bits, signed or not, AND, OR, XOR, NOT, NAND, NOR, shifts and rotations. Click a bit to change it |
| Graph | Up to six functions with their zeros, turning points and intersections, area, slope and a table |
| Graph Lab | Works like Desmos: any number of lines with curves, equations such as `x^2 + y^2 = 9`, areas such as `y < x`, polar curves, points, curves with t, your own functions and their derivatives, functions in pieces, and sliders that can play |

Drag the plane to move it, scroll to change its size, and point at a curve to read it. Graph Lab keeps its lines for the next time, and saves them as a file or a picture. Desmos itself is not open source and cannot be shipped with Breteus; the button *desmos.com* opens the original in Chromium. Not in Graph Lab: data tables, regression, 3D, and accounts.

## Game Bar

**Super+G** opens it over any program, also over full-screen games. It is written in Rust and takes memory only while it is in use.

- **Record** makes an MP4 (H.264 and AAC) in Videos/Captures. Switches choose the computer's sound, the microphone, the pointer, and 30 or 60 frames per second. A small display with the time and a stop button shows that it runs. It hides behind full-screen windows, so it is not in the video of a game; on the desktop it is.
- **Screenshot** goes into Pictures and onto the clipboard. The Game Bar itself is not in the picture.
- **Performance** shows frames per second, processor, memory, and graphics load where the driver reports it (AMD and NVIDIA). *Keep on the screen* leaves one line of figures over the game. The frames are those that reach the screen, so a still picture counts as 0 or 1.
- With several screens it records the one in use. A recording ends by itself, and is kept, when the screen changes its size or less than 300 MB are free.
- The processor makes the video, not the graphics chip. On one slow core that takes about a third of it at 1280×800, so on a small machine a game may run slower while recording. In the live session recordings are kept in memory and are gone after a restart.
- Not in it: saving the last 30 seconds afterwards, recording a single window, and streaming.

## Windows programs

Double-click an `.exe` or `.msi` file. Breteus shows its name, version and maker, and *Run* starts it. Wine 11 does the work and is on the ISO, so nothing has to be downloaded, and it runs in the live session too.

- **First use** prepares a Windows folder for you in `~/.wine`. That takes a minute or two and 540 MB per user. After that programs start in seconds.
- **Which programs:** 32-bit and 64-bit ones, installers, .NET Framework programs (Wine Mono is included) and those that show web pages. Installed programs appear in Start with their icon. For a program without an installer, tick *Add it to the Start menu*.
- **Command-line programs** open in Terminal. There you can also start one by its name: `./program.exe`.
- **Uninstall** them in Settings > Apps & Startup, like any other app.
- **What does not work:** the Windows version of Google Chrome (use Chromium), Windows drivers, programs that need one (many anti-cheat and copy-protection systems), programs for ARM processors, and some large ones such as current Adobe and Microsoft Office versions. DOS programs need DOSBox: `sudo apt install dosbox`.
- **Safety:** a Windows program can read and change your files, as on Windows. Viruses for Windows may do harm here too.
- **Memory:** Wine takes none until you start a program.

## Android apps

Double-click an `.apk` or `.aab` file, or open **Android** from Start. The app is ours, in Rust; behind it Waydroid runs a complete Android 13 (LineageOS) in a container. A container needs no second virtual machine, so it also works when Breteus itself runs in one, where emulators such as Google's do not.

- **First use** downloads Android, 1.1 GB, and unpacks it to 2.2 GB. It is not on the ISO, which would nearly double. The live session has no room for it: install Breteus to a disk first.
- **Memory:** 3 GB or more are recommended. When it is off, Android takes none. It starts when you open an app, which takes one to three minutes; after that apps open in seconds.
- **Speed:** without a graphics card, as in most virtual machines, the processor draws everything. Simple apps work, games do not.
- **Which apps:** those for x86_64 and those without processor-specific code. Apps with code only for phone processors (ARM) are refused with an explanation.
- **`.aab` files** are made for app shops, not for installing. Breteus turns the main part of one into an app and signs it with a key of this computer. Parts that a shop would add for certain devices or later are left out.
- **Network:** the setup adds three firewall rules named *Network for Android*. Without them Android has no internet.
- **Google Play** is not included. Apps come as files, for example from f-droid.org.

Installed apps appear in Start. *Look inside* shows an app's files and permissions without installing it.

## File types

Double-click a file from Windows, macOS, Unix or Linux, and Breteus shows what is in it:

| Kind | What you see |
|---|---|
| Text, scripts, settings, dotfiles (`.reg`, `.ini`, `.ps1`, `.service`, `.bashrc`, …) | The text in Notepad, which keeps UTF-16 and Windows-1252 files as they are |
| Archives, packages and disk images (`.cab`, `.msi`, `.wim`, `.dmg`, `.vhdx`, `.iso`, `.rpm`, `.pkg.tar.zst`, …) | The files inside; double-click one to open it, or *Unpack here* |
| Programs, libraries and drivers (`.exe`, `.dll`, `.sys`, `.so`, `.ko`, `.dylib`, …) | What they are made for, their version, and what they need and offer |
| Windows data (`.lnk`, `.evtx`, `.evt`, `.dmp`, registry `.dat`, `.nls`) | Shortcut targets, events, the reason of a crash, registry keys |
| Mac data (`.plist`, `.webarchive`, `.DS_Store`, `.bom`, `.mobileconfig`) | Their contents as an outline or table |
| Certificates and keys (`.cer`, `.p7b`, `.pfx`, `.cat`, `.gpg`, `.sig`) | Owner, issuer, dates; `.pfx` asks for its password |
| Pictures and pages (`.psd`, `.dng`, `.icns`, `.ani`, `.ps`, `.eps`) | The picture |
| 3D models (`.obj`, `.dae`, `.usdz`) | A model to turn with the mouse |
| Contacts, events, rich text, manual pages, system logs (`.vcf`, `.ics`, `.rtf`, `.1`, `.journal`) | Readable text |

Every file also has the tabs *Text inside* and *Bytes*. To read is not to run: Mac programs show their contents but do not run; Windows ones do both. A few formats are secret or encrypted, so only the readable text inside them is shown: `.etl`, `.tracev3`, `.asl`, compiled AppleScript, signed Apple Shortcuts and keychains. Copy-protected `.m4p` music does not play.

## Desktop

The top bar shows the user, the workspace, the network and the battery. The workspace button in the taskbar opens the workspaces.

**Video wallpaper:** Settings > Personalization > *Add video…*. Breteus converts the first minute to a small silent video. It pauses while a window fills the screen and on the lock screen, which shows one frame. In a virtual machine or without a graphics card it has 960×540 points and 15 frames a second, as the processor draws it.

**Night Light** and **Focus Mode** are buttons in the Control Center (Super+A). Night Light makes the screen warmer; Settings > Displays sets how much. A graphics card shifts the colours itself. Virtual machines cannot, so there a warm film lies over the screen, which also brightens black a little and shows in screenshots. Focus Mode hides alerts, except urgent ones. They wait in the notification list (Super+N).

**Switch user** locks your session and shows the login screen; both people stay logged in. Choosing somebody who is still logged in returns to their open apps.

**Hibernate** saves the memory to the disk and turns the computer off. It needs an installed system, for which the installer makes a swap file as large as the memory plus 1 GB (at most 17 GB) when the disk has room. Linux refuses it while Secure Boot is on.

## Firewall

Settings > Firewall. It is on from the start and blocks incoming connections. There you can also block outgoing ones, add rules for a port, a service, a direction and an address, see which programs wait for connections and whether others reach them, and see what was blocked. When two rules fit, the upper one counts; new rules go to the top. Rules apply to ports and addresses, not to single apps; for Flatpaks, Settings > App Permissions can take away the network.

## Wi-Fi, Bluetooth, time and power

Control Center (Super+A) has *Wi-Fi networks* and *Bluetooth devices*, which open the lists in Settings. A virtual machine does not see the adapters of the computer it runs on: its network arrives as a wired connection, and Bluetooth needs a USB adapter that is passed on to it.

Settings > Date, Time & Location sets the clock, by hand or automatically, and the country and city.

The power profile applies what the computer offers: its firmware's profiles, or else the processor's own speed control. In a virtual machine only the host can change the processor's speed.

## Configure

Settings writes `~/.config/breteus/theme.toml`; `/etc/breteus/theme.toml` holds the system defaults. Edits to the file apply to open windows at once. Settings > Advanced Config edits the same file and checks it before saving.

## Terminal

Ctrl+C copies when text is selected and stops the running program otherwise; Ctrl+V pastes. Ctrl+Shift+C/V, Ctrl+Insert, Shift+Insert and the right-click menu work as well.

What you type is white, output is green, and errors are red. "Errors" means the error channel of a program (stderr). Programs that report normal progress there, such as git, curl and docker, get red only on lines that sound like an error. Programs that choose their own colours keep them, and full-screen programs such as nano and vim use neutral text. When a program prints output and errors within the same moment, the errors can appear just below the output.

## Install software

Click a finished download in Chromium, or double-click it in Files:

| File | What happens |
|---|---|
| `.deb`, `.AppImage`, `.flatpakref`, `.flatpak` | Installs, then offers to open the app |
| `.zip`, `.tar.gz`, `.tar.xz`, `.7z`, `.rar` | Unpacks into a folder and shows it |
| A Linux program or script | Asks before running it; programs can be added to Start |
| `.exe`, `.msi` | Shows who made it, asks, and runs it; see [Windows programs](#windows-programs) |
| `.apk`, `.aab` | Installs and runs it in Android; see [Android apps](#android-apps) |
| `.rpm`, `.dmg`, `.snap` | Shows what is inside and says which version to download instead |

**In the live session apps are kept in memory**: there is room for a few small ones, and they are gone after a restart. The installer says so when an app does not fit. Install Breteus to a disk first to keep apps.

Other ways:

- `apt install …`, with every Ubuntu component enabled. snapd is blocked.
- Flatpak with Flathub registered: `flatpak install flathub org.gimp.GIMP`
- Chromium's **Install page as app**. Installed web apps appear in Start.
- `breteus-gaming-setup` adds 32-bit libraries, Steam, Lutris and MangoHud (about 2 GB, installed systems only). Steam then downloads itself on its first start; for several minutes it shows no window.
- `breteus-parallels-setup` installs Parallels Tools from the CD that Parallels attaches.

## Build

Needs root on Linux or WSL2, 25 GB free on a Linux file system, and internet access. Nothing is installed into the host: the tools live in their own Ubuntu root in `/var/lib/breteus-build`.

```sh
sudo build/build-all.sh           # everything; finished stages are reused
sudo build/build-all.sh --clean   # from scratch, keeping downloads
sudo tests/smoke-test-qemu.sh     # start the ISO in QEMU on BIOS and UEFI and use it (needs /dev/kvm); "secure" tests Secure Boot
sudo tests/install-test-qemu.sh   # install to a virtual disk and start that
sudo tests/apps-test-qemu.sh      # then install a .deb, AppImages and a Flatpak on that disk and start them (1.2 GB of downloads)
sudo tests/file-types-test.sh     # one genuine file of every type in the list: which app opens it, and does it read it (needs a finished build)
sudo tests/speed-test-qemu.sh     # idle load, memory and app start times on one core and 2 GB
sudo build/check.sh test          # unit tests; "lint" runs clippy
```

| Path | Contents |
|---|---|
| `crates/` | The Rust programs. `breteus-theme` holds the design tokens, `breteus-ui` the shared widgets |
| `rootfs-overlay/` | Files copied over Ubuntu: units, PAM, polkit, defaults, and a repaired VirtualBox driver in `usr/src` |
| `build/` | `01` Rust, `02` packages, `03` configuration, `04` ISO |
| `assets/` | Logo, icons, Plymouth and GRUB themes, wallpapers |
| `DESIGN_EXTRACTION.md` | How the supplied design maps to code |

`build/packages.list` names the packages. The build checks each name against the archive first and stops if one is missing.

## Speed on small machines

- **VirtualBox driver.** Linux 7.0's `vboxguest` calls the hypervisor 1,000 times a second instead of once in two seconds. Breteus ships the same driver with that line fixed, and builds it again when the kernel is updated inside VirtualBox. Secure Boot refuses it, as it is unsigned; the original is used then.
- **The mouse pointer** goes to the graphics card, also in virtual machines. Drawing it into the picture redrew the screen twice per movement.
- **CD drives** are asked every 30 seconds instead of every 2 whether the disc changed, in virtual machines only. The live system never asks its own disc.
- **Without a graphics card** animations are off and Chromium leaves its 3D drivers unloaded.
- **In the live session** Chromium does not download its on-device models (43 MB, into memory, after every start). One of them helps to spot phishing pages; the Safe Browsing lists still work. Installed systems keep Chromium's normal behaviour.
- **Below 4 GB** Chromium starts with Memory Saver on (Settings > Performance in Chromium) and uses fewer processes. **At 3 GB or less** Breteus apps draw without a graphics driver of their own. The installer's swap file helps on machines with little memory.
- **After login** the files that Chromium and the apps start with are read into unused memory.
- Updates and other maintenance run only when nothing else needs the processor. If memory runs out, a browser tab is ended instead of the desktop freezing.

## Design decisions

- **labwc is the compositor, not one of our own.** The brief preferred smithay and allowed a hardened backend. labwc is small, maintained, and handles XWayland, session lock, output changes and software rendering. Breteus only talks to it through the `Backend` trait in `breteus-compositor-iface`.
- **GTK 4 instead of Slint**, because the shell and the lock screen need the layer-shell and session-lock protocols.
- **The supplied design wins over the brief where they disagree**: 2 px corners and flat black surfaces, not large rounding, blur and springs. labwc has no window open and close animations.
- `/etc/os-release` keeps `ID=ubuntu`, so installers from Docker, Google and Microsoft recognise the system.

## Known limits

- The installer uses a whole disk, without dual boot or encryption.
- No tray for third-party status icons (StatusNotifier).
- VirtualBox shared clipboard and automatic screen resizing are not available; choose the resolution in Settings > Displays.
- After you change your password, the keyring (saved Chromium and app passwords) keeps the old one.
- A new keyboard layout applies fully after the next login.
- App permissions can be changed for Flatpaks. `.deb` packages and AppImages run with your account's access. Some Electron AppImages refuse to start because Ubuntu restricts their sandbox.
- In QEMU, waking from sleep needs a guest without the virtual USB 3 controller and with `-device VGA`: the first hangs while waking, the second (virtio) stays dark.
- The live system loads its AppArmor profiles for a few seconds after the login screen appears. Chromium and Flatpaks start only after that.
- In virtual machines Chromium has no WebGL, so 3D pages such as Google Earth do not work there.
