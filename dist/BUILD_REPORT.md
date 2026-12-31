# Breteus 1.0 build report

Built 2026-12-31 from scratch from this folder on Windows 11 with WSL2.

| | |
|---|---|
| File | `breteus-amd64.iso`, 1,831,286,784 bytes (1.71 GiB) |
| SHA-256 | `c2a91bbed6a83e305f1962cc1add745defc1e45bc725b1c5ff3eeed44e8c9c4c` |
| Base | Ubuntu 26.04 LTS, kernel 7.0.0-56-generic |
| Packages | 1,032 |
| Unpacked system | 4.5 GB, of which Windows programs take 1.1 GB |
| Chromium | 159.0.8154.112, from Linux Mint |
| Media apps | VLC 3.0.23, Amberol 2025.1 (Music Player), Loupe 50.0 (Photo Viewer), Snapshot 50.0 (Camera) |
| Windows programs | Wine 11.0 with Wine Mono 10.4.1 and Wine Gecko 2.47.4, from WineHQ |
| Android | Waydroid 1.6.3. Android itself is downloaded at first use |
| Compositor | labwc 0.9.3 |

## Tested on this exact file

QEMU, 1 core and 2048 MB unless noted.

| Test | Result |
|---|---|
| `tests/smoke-test-qemu.sh bios` | 52 of 52 |
| `tests/smoke-test-qemu.sh uefi` | 52 of 52 |
| `tests/smoke-test-qemu.sh secure` (Secure Boot on) | 53 of 53 |
| `tests/install-test-qemu.sh` (installs, starts the disk on BIOS, UEFI and Secure Boot; switches users, hibernates and resumes) | All passed |
| `tests/apps-test-qemu.sh` (a `.deb` with dependencies, AppImages and a Flatpak through the desktop; an archive, a photo, a song and VLC; a 32-bit Windows installer and its program, a 64-bit Windows program and a broken one; a second user) | 29 of 29 on the second run. On the first, a slow internet connection ran into the time limit for the Flatpak; the test now waits longer |
| `tests/file-types-test.sh` | 327 of 327 files, all 309 names in the list |
| `build/check.sh test` | 108 of 108 |
| `build/check.sh lint` (clippy, warnings are errors) | clean |

| Live session on 1 core and 2048 MB | BIOS | UEFI |
|---|---|---|
| Login screen drawn, from power-on | 28 s | 29 s |
| Memory in use, idle desktop (goal: 450 MB or less) | 416 MB | 397 MB |
| Memory in use with Chromium just started, showing a new tab | 637 MB | 616 MB |

During the BIOS smoke test another program filled this computer's memory, and the login screen took 76 s; the 28 s are from a start afterwards.

The smoke test covers: dark boot with the splash, password setup and login, the desktop, idle memory, a sleeping processor, 12 apps, a command in Terminal, its three colours, pasting with Ctrl+V, Super+R, the Performance power profile, the load history, a firewall rule, the firewall reset, adding and removing workspaces, Alt+F4, night light, focus mode, the Game Bar with a recording and a screenshot, live accent and wallpaper change, lock and unlock with a wrong and the right password, failed services, critical journal entries, crashes, AppArmor and Flathub.

## Chromium instead of Google Chrome

Google does not allow others to pass Chrome on, so a public image cannot contain it. Chromium comes from Linux Mint's archive, which had the same version as Chrome on the day of the build; Debian's and the xtradeb archive were three versions behind, and Ubuntu's own package needs snap.

By hand in QEMU, on this exact file:

- The default browser for links and web pages, also from Start's search; its own icon on Home and in the taskbar; no start page of Linux Mint
- An H.264 video in a page plays; AAC, MP3, VP9 and AV1 are reported as supported. No Widevine, so Netflix and similar services do not play
- A downloaded `.deb` clicked in Chromium opens the Breteus installer
- A web page installed as an app appears in Start and opens in its own window with its icon
- The sandbox is on. Google's test page for harmful sites is blocked, but only once the lists have arrived, a few minutes after the very first start
- Google Chrome from Google's own `.deb`, on an installed system: installs through the Breteus installer and starts up to its terms
- The automatic updates accept Linux Mint's archive for Chromium. No update was waiting, so none was installed

Found on the way and fixed: the list of packages lacked two that the build folder still had from earlier work, so a build from a fresh copy of the source failed.

## Game Bar

By hand in QEMU with one core and 2 GB, on the build of 28 December:

- A recording of 15.8 s with a test tone, examined with ffprobe: H.264 1280×800, 256 frames that match what the window drew, AAC, both tracks from 0 to the end, the 8 s tone without a gap
- The microphone, replaced by a tone, is in the recording and silent from the moment of muting. The real microphone was not used
- Super+G over a full-screen window; the recording display hides there, the line of figures stays and lets the pointer through
- Stopping from the bar, from the keys and by a change of the screen size (the file is complete each time); a second screen; a click on "Recording saved" plays it in VLC
- In VirtualBox, on the same build: the bar opens, and the very first recording after a start is complete, with sound. The recorder took 11% of the core while little moved. The recording display keeps a small empty space at its right, a blemish left as it is
- Load on one core of this laptop: about a third for the recorder at 1280×800 with 15 to 20 changes a second. The bar takes 54 MB while open, nothing when closed

Found on the way and fixed: the very first recording lost its first ten seconds, because GStreamer first made an index of its plug-ins. The index now comes with the system, which also helps Camera and Music Player.

Not tried: a real game, a real graphics card, 60 frames per second under load, the figures of an AMD or NVIDIA chip, a full disk.

## Windows programs, night light and focus mode

By hand in QEMU with one core and 2 GB, on builds of 28 December.

| Program | Kind | Result |
|---|---|---|
| 7-Zip 25.01 | 32-bit installer | Installed; its file manager and its help (a web page inside a Windows window) open from Start; removed in Settings, files and Start entries gone |
| Notepad++ 8.8.5 | 64-bit installer | Installed, opens, takes typing |
| PuTTY 0.85 | 64-bit, no installer | Runs, added to Start with its icon; also runs in VirtualBox |
| plink | command line | Runs in Terminal |
| KeePass 2.57 | .NET Framework | Opens; no database was made |
| Discord | Squirrel installer, Electron app | Installs and starts; tried up to its own update, without an account. Its loading animation is a black window |
| 7-Zip 25.01 | `.msi` package | Its setup opens; not carried out |
| Python 3.12, Git 2.47, Telegram, WinRAR, Steam, Firefox, Spotify | installers | Their setups open; not carried out. AnyDesk opens and connects |
| Google Chrome for Windows | installer | **Fails**: "Startup error: 0x124fb". Use Chromium |

The first program prepared the Windows folder in 66 seconds and 540 MB. With it and Notepad++ open, 1.1 of the 2 GB were in use; most of that is the folder itself, which the live session keeps in memory.

- **Night light** did nothing in virtual machines before: their screens have no colour tables. There a warm film now lies over the screen, and clicks and typing go through it. For real graphics cards the colour table was read back from the kernel's test graphics driver: at 3000 K, white went from 65280 to 65280, 46986, 27979 (red, green, blue), and back to normal when switched off. Also switched on and off in VirtualBox on an earlier build of the day. Not tried on a real card
- **Focus mode** worked for new alerts. It now also clears the ones on the screen when it is switched on. Muted alerts wait in the notification list, urgent ones still show

Direct3D 9, Direct3D 11 and OpenGL were checked with a small 32-bit and 64-bit test program: all draw, on the processor when there is no graphics card.

Found on the way and fixed: installers made with Squirrel (Discord, and by the same design Slack, GitHub Desktop and others) ended with "Installation has failed", because a registry folder was missing that Windows always has; Wine offered itself for `.bat` and `.url` files, which would have run a `.bat` without asking; its tray icons appeared in a stray window at the top left, now at the lower right; the list of installed apps in Settings took over 20 seconds on a slow disk, as it asked the package system once per app; Enter in the question before running a program ticked a box instead of pressing *Run*.

## The seven changes of 28 December

| Change | How it was checked |
|---|---|
| Real webcam and microphone | In VirtualBox with this laptop's own devices: the Camera app showed the live 1280×720 picture of the HP TrueVision webcam, and Voice Recorder recorded from the built-in microphone (a quiet room, so only faint sound). Only brightness and loudness were measured; picture and sound were deleted |
| Real Wi-Fi | **Not possible in a virtual machine**: the laptop's card (Realtek RTL8822CE) is a PCIe device, which VirtualBox and WSL cannot pass on. Its driver `rtw88_8822ce` and its firmware are in the image |
| Real Bluetooth | **Not done**: passing the adapter to a virtual machine disconnects the Bluetooth keyboard in use. Its firmware is in the image |
| One workspace button | In QEMU with pointer and keys: opened, one added with **+**, removed with **×** and by key; windows moved to the workspace beside it (also in the smoke test) |
| Top bar | User, workspace, network and battery, nothing else. The real battery level showed in VirtualBox |
| Firewall | A connection from outside was refused, listed as blocked, and got through after a rule was added in Settings (also in the smoke test, without the page) |
| Video wallpaper | An H.264 video added through the file chooser; plays and repeats; pauses under a maximized window and on the lock screen. On one core it takes about 17% of the processor at 1280×800 |
| File types | `tests/file-types-test.sh`: one genuine file for each of the 309 names in the list, 327 in all. Windows files came from this computer, the others were made with the formats' own tools or byte by byte. Checked is which app opens the file and that it gets at the contents |
| Alt+F4 | Closes the window in use, otherwise shows the power window. Hibernate and Switch user on an installed system in QEMU (also in the install test) |

Faults found on the way and fixed: Ubuntu's firewall logged nothing until its first change; GTK's own video player used 200 MB and a whole core and did not repeat; iPhone photos (HEIC) needed a decoder that was missing; `vim` was the default app for C headers; the file chooser had no title bar; Alt+F4 on an empty workspace could close a window on another one.

Limits of the file types: `.etl`, `.tracev3`, `.asl`, compiled AppleScript, signed Shortcuts, keychains and AppleDouble (`._…`) show the readable text inside them, not their full structure. Protected `.m4p` music was not tried and cannot play.

## Calculator

Its arithmetic, number formats, graph analysis and Graph Lab have 14 unit tests. By hand in QEMU: all five modes; `255 xor 15` in four number systems with its bits; in Graph Lab a sine with sliders, a circle from its equation, a shaded inequality, a polar curve, 1/x, points and a user's own function in one picture. Not tried by hand: every single key, very large tables, saving a picture.

## Android and .apk, .aab files

In QEMU with 2.4 to 2.7 GB and 3 to 4 cores, without graphics acceleration.

On a system installed from the build just before this one, which differs from it only in the three firewall fixes below: a double-click on an `.apk` in Files, the setup with its download (1.1 GB, 6 minutes), the start (about 3 minutes), the installation, and internet inside Android.

Before that, with the newest programs copied into an installed system:

- An `.apk` from F-Droid (Fossify Calculator) opened in its own window with its icon in the taskbar, and used with the mouse
- The same app as an `.aab` bundle: converted, signed, installed and started up to its first picture. Google's own `apksigner` accepts the signature
- Internet inside Android: address, names and connections
- Refusals with the reason: an app of the same name from another maker, and a file that belongs to somebody else
- Removing an app, stopping Android (its memory is free again)

Found on the way and fixed: the firewall kept Android off the network; Waydroid's own installer reported success when Android had refused; converted bundles with native code were refused; handing over an app took the file away from its owner; the window called a resting Android "off". In the firewall, *Reset* and *Remove* failed on Android's forwarding rule, and the page described that rule as open to every computer and took it into account for other programs.

Only this one app was tried. Apps with their own login, games, sound, camera and the clipboard in Android were not.

## Speed on 1 processor core and 2048 MB

Measured on 27 December, on the build before the calculator, Android and the newer changes, in VirtualBox 7.2.22 on a laptop (Core i3-1125G4) where Windows holds the processor's virtualization for WSL2, the slowest way to run VirtualBox. Live session, VMSVGA, no 3D. "Before" is the build before the speed work.

| Median of three starts each (range) | Before | Now |
|---|---|---|
| Login screen, from power-on | 42 s (25–52) | 33 s (18–34) |
| First start of Chrome after login | 15.7 s (12–22) | 6.5 s (3–10) |

The laptop's own speed varied by a factor of two during the day, so old and new were started in turn and only runs made together are compared.

| In QEMU, live session | BIOS | UEFI |
|---|---|---|
| Memory in use, idle desktop (goal: 450 MB or less) | 407 MB | 376 MB |
| Memory in use with Chrome open | 533 MB | 532 MB |
| Login screen drawn, from power-on | 24 s | 47 s |

What was slow:

| Cause | Effect | Now |
|---|---|---|
| A fault in Linux 7.0's VirtualBox driver | 1,170 timer interrupts and 1,000 calls to VirtualBox a second, all the time | 27 a second |
| The kernel asked the virtual CD drive every 2 s whether the disc changed | The core stood still for up to a quarter of a second each time | Never in the live system, every 30 s otherwise (virtual machines only) |
| The mouse pointer was drawn into the picture | Two screen updates per movement, a third of the core | One cheap update |
| Chrome loaded 3D drivers that it cannot use in a virtual machine, and 43 MB of models in every live session | Slow first start, then half the core busy with the download | Neither |
| Console font set-up, compiling 150 security profiles, a graphics card check, a settings migration | About 20 s of work before or during login | Done at build time, only on real hardware, or on demand |
| Start-up image of 97 MB, read through the BIOS | | 72 MB |

## The eleven changes of 27 December, checked by hand

In QEMU with one core and 2 GB, on the builds of that day:

- **Home and top bar**: only app icons; no clock in the top bar. Icons moved within Home, from Start to Home, and from Home to the taskbar. A text file dropped on a taskbar app opened in that app
- **Files**: a disk with two partitions appeared by itself, opened after the password, and showed its use. Several files dragged at once, moved within a drive and copied to another, and copied with Ctrl. Side buttons, middle click, Ctrl+wheel, right click
- **Windows keys**: Super+R with `winver`, `explorer`, `diskmgmt.msc`, `df -h /` and app names; Super+D, X, N, K, E, 4, plus; Alt+Space; Print and Super+Shift+S with the picture on the clipboard. The remaining keys are in the configuration but were not pressed
- **Terminal**: Ctrl+C with and without a selection, Ctrl+V, Shift+Insert, the menu
- **Voice Recorder**: recorded and stopped; the virtual microphone is silent, so no sound was heard. Pause, rename and delete not tried
- **Camera**: a test picture from a virtual webcam, a photo and a video
- **VPN**: a configuration pasted in, connected to a WireGuard server set up for the test, traffic both ways. No commercial provider tried
- **Wi-Fi**: a virtual access point found, joined with its password, address received
- **Bluetooth**: a virtual phone found, paired after confirming the code, connected. Its keyboard and PIN dialogs are only unit-tested
- **Power profile**: Performance accepted. The old error came from a service that refuses it on hardware without a driver for it, as in every virtual machine
- **Date, time and location**: clock set by hand and back to automatic, country chosen by search
- **Task Manager**: the last 30 minutes with values on hover and the busiest processes. Saved as CSV

In VirtualBox 7.2.22 (2 GB, 1 core), on the build of that day: starts, no failed services, Performance accepted, a clock set by hand stays although VirtualBox normally corrects it, and returns when set to automatic.

## Checked by hand in QEMU on the build before the speed work

- Live session with 2 GB: a `.deb` clicked in Chrome installs and opens with its **Open** button; VS Code is refused with the reason and a button to install Breteus
- Installed system: unpinning from Home, pinning from the taskbar and with the + button; pins survive a restart

## Checked by hand in QEMU on the build before that, or on the same programs copied into a running system

- Terminal colours in bash and zsh, with git, curl, sudo, nano and a mix of output and errors
- Pinning one app to Home, the taskbar and Start from the search results
- Telegram from its `.tar.xz`: unpacked, run, added to Start
- A video, a song and a picture in the new apps

## Audit on the installed system, on earlier builds

- Docker from its official script: containers run, reach the internet and publish a port
- VS Code (Microsoft's `.deb`), OBS Studio, Blender, Lutris, MarkText (Electron AppImage), and Steam up to its sign-in screen. No account was used and no game was run
- Uninstalling a `.deb` and an AppImage from Settings
- Notepad save, copy, rename and trash in Files, a screenshot, a USB stick plugged in, mounted and ejected
- Adding a user, logging out, logging in as that user, restarting from Start, the power button, locking after 10 idle minutes
- `build-all.sh --clean` from start to finish: 14 minutes

The audit found and fixed:

| Problem | Effect |
|---|---|
| The package installer never downloaded package lists | A `.deb` that needed other packages failed on every new system, with the message "[no choices]" |
| The system service could not write to `/home` | Adding a user in Settings always failed and left half an account |
| AppImages whose launcher is a link were refused; those for another processor were "installed" | KeePassXC and similar apps could not be installed |
| Common libraries were missing | Some Qt and OpenGL AppImages did not start |
| apt's recommended packages were off | Apps arrived incomplete, for example OBS without its icons |
| The selected GTK 3 theme was not in the image | GTK 3 apps were light, Lutris unreadable |
| Enter in a dialog did not press the highlighted button | It cancelled an installation |
| Flatpak installation showed only "Starting…"; the resolution menu kept a rejected value; names were cut off in Start and the taskbar; "mark text" did not find MarkText | |

## Checked by hand in a virtual machine, on earlier builds

- VirtualBox 7.2.22 with the settings in `tests/vm-checklist.md`: BIOS to the desktop, Terminal and Chrome; EFI to the login screen
- Boot menu
- Administrator prompt: wrong password refused, firewall switched off and on again
- The other eleven Settings pages open; notifications, calendar, Control Center, file chooser
- Chrome loads a page from the internet
- Task Manager figures against `top` under a real load
- `apt install`, listing Flathub's catalogue
- Sleep and wake to the lock screen (QEMU with a plain VGA card and no USB 3 controller; with those devices QEMU does not come back, see the README)

## Not tested

- **Wi-Fi and Bluetooth on real hardware** (see the seven changes above). Starting this computer from a USB stick with the ISO is the way to try both
- How the mouse feels in a VirtualBox window: VirtualBox confirmed that it receives the pointer, but the tests ran without a window
- The swap file and the memory limits under real pressure, with many tabs open
- **Breteus directly on a computer, without a virtual machine**: touchpad, brightness, sleep and hibernation, NVIDIA and AMD graphics, several monitors, USB sticks written with Rufus or balenaEtcher
- **VMware and Parallels**: neither is available on the build computer. The settings in the checklist come from their documentation
- Android with a graphics card, in VirtualBox, and with exactly 2 GB
- `breteus-parallels-setup`; a game in Steam; Blender and OBS with a real graphics card
- Windows programs other than those above: games, sound, printing, Microsoft Office, Adobe programs
- Night light on a real graphics card
- The unattended updates themselves
- This build in VirtualBox

## Differences from the brief

- labwc is the compositor instead of a smithay one, behind the `Backend` trait. No window open and close animations.
- Corners are 2 px and surfaces are flat, as in the supplied design, instead of rounded corners, blur and springs.
- VLC keeps its own light control bar, and runs through X11 so that the video stays inside its window.
- The installer takes a whole disk. arm64 is not implemented.
