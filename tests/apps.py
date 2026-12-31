"""On the disk that install.py made: install a .deb, AppImages and a Flatpak through the desktop, start them, and check the logs. Downloads about 1.2 GB."""
import argparse, json, subprocess, sys, time
from vm import VM

p = argparse.ArgumentParser()
p.add_argument("--disk", required=True)
p.add_argument("--out", required=True)
a = p.parse_args()
PASSWORD, USER, bad = "installed 26", "sam", 0
KEEPASS = "https://github.com/keepassxreboot/keepassxc/releases/download/2.8.0/KeePassXC-2.8.0-1-%s.AppImage"


def check(name, ok, detail=""):
    global bad
    bad += not ok
    print(("PASS " if ok else "FAIL ") + name + (f": {detail}" if detail and not ok else ""), flush=True)


subprocess.run(["mkdir", "-p", a.out], check=True)
disk = f"{a.out}/apps.qcow2"  # an overlay, so the installed disk stays clean
subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", "-b", a.disk, "-F", "qcow2", disk], check=True)
vm = VM(a.out, "uefi", 2048, disk=disk)


def user(script, **kw): return vm.user(script, name=USER, **kw)
def has(test): return lambda: user(test)[0] == 0


def open_file(name):
    """Open a file in ~/Downloads the way Files does, and answer the question with Enter."""
    app = user(f"gio mime $(gio info -a standard::content-type ~/Downloads/{name} | sed -n 's/.*content-type: //p') | head -1")[1]
    check(f"{name} belongs to App Installer", "org.breteus.PackageInstaller" in app, app)
    user(f"systemd-run --user --quiet breteus-pkg-installer ~/Downloads/{name}")
    time.sleep(4); vm.shot(f"{name}-1-question"); vm.keys("ret")


def dismiss(name):
    """Let the installer finish and show its result, then close it, so that no late window takes the next key press."""
    vm.until(lambda: vm.run("pgrep -x 'apt-get|dpkg|flatpak'")[0] != 0, 120, 2)
    time.sleep(6); vm.shot(f"{name}-2-result"); vm.run("pkill -f breteus-pkg-installe[r]"); time.sleep(1)


try:
    vm.boot_watch(); vm.wait_agent(); time.sleep(1)
    vm.type(PASSWORD); vm.keys("ret")
    if not vm.until(lambda: vm.running("breteus-shell"), 40): raise RuntimeError("no desktop")
    time.sleep(6)
    # A slow download must not end at the lock screen, which would take the keys of every later step.
    user("mkdir -p ~/.config/breteus; printf \"[session]\\nlock_after_minutes = 0\\n\" >> ~/.config/breteus/theme.toml")
    check("a new system has no package lists yet", vm.run("ls /var/lib/apt/lists/*Packages*")[0] != 0)

    # Separate lists, so that the system keeps looking new to the installer.
    apt = "apt-get -o Dir::State::lists=/tmp/lists"
    vm.run(f"mkdir -p /tmp/lists/partial && {apt} -qq update", timeout=120)
    url = vm.run(f"{apt} download --print-uris gnome-sudoku")[1].split("'")[1]
    code, text = user(f"cd ~/Downloads && curl -fsSL -o sudoku.deb '{url}' && curl -fsSL -o good.AppImage '{KEEPASS % 'x86_64'}' && curl -fsSL -o arm.AppImage '{KEEPASS % 'aarch64'}' && curl -fsSL -o calculator.flatpakref https://dl.flathub.org/repo/appstream/org.gnome.Calculator.flatpakref", timeout=240)
    check("packages downloaded", code == 0, text)
    plan = vm.run(f"{apt} -s install obs-studio")[1]
    check("apps come with their recommended packages", "Inst qt6-svg-plugins" in plan, plan[-300:])

    open_file("sudoku.deb")
    time.sleep(3); vm.type(PASSWORD); vm.keys("ret")
    check(".deb installs together with what it needs", vm.until(lambda: vm.run("dpkg-query -W -f '${Status}' gnome-sudoku libqqwing2v5")[1].count("install ok installed") == 2, 150, 2), vm.run("journalctl -b -u breteus-daemon -n 5 --no-pager")[1])
    dismiss("sudoku.deb")

    open_file("arm.AppImage"); time.sleep(4)
    check("AppImage for another processor is refused", not has("ls ~/Applications/arm.AppImage")())
    dismiss("arm.AppImage")
    open_file("good.AppImage")
    check("AppImage installs with its name and icon", vm.until(has("grep -q ^Name=KeePassXC ~/.local/share/applications/appimage-good.desktop && test -s \"$(sed -n s/^Icon=//p ~/.local/share/applications/appimage-good.desktop)\""), 40), user("cat ~/.local/share/applications/appimage-good.desktop")[1])
    dismiss("good.AppImage")

    open_file("calculator.flatpakref"); time.sleep(20); vm.shot("calculator.flatpakref-progress")
    check("Flatpak installs", vm.until(lambda: vm.run("pgrep -x flatpak")[0] != 0, 1500, 3) and has("flatpak info org.gnome.Calculator")(), user("flatpak list")[1])
    dismiss("calculator.flatpakref")

    # What Chromium does with a finished download. KillMode keeps the app when the launching unit ends.
    def download(name): user(f"systemd-run --user --quiet --property=KillMode=none xdg-open /home/{USER}/Downloads/{name}")
    user("cd ~/Downloads && mkdir -p tool-1.0 && cp /usr/bin/true tool-1.0/tool && tar -cJf tool.tar.xz tool-1.0 && rm -r tool-1.0 && cp /usr/share/backgrounds/breteus/grid.png photo.png"
         " && python3 -c \"import wave; w = wave.open('song.wav', 'wb'); w.setparams((1, 2, 8000, 0, 'NONE', '')); w.writeframes(bytes(16000 * 30))\"")
    download("tool.tar.xz")
    check("an archive opened from Chromium is unpacked", vm.until(has("test -x ~/Downloads/tool/tool-1.0/tool"), 20), user("ls -R ~/Downloads")[1])
    # Windows programs: a 32-bit installer, then the program it installed, from its Start entry.
    code, text = user("cd ~/Downloads && curl -fsSLO https://www.7-zip.org/a/7z2501.exe && curl -fsSLO https://the.earth.li/~sgtatham/putty/latest/w64/putty.exe && cp putty.exe putty-dos.exe && truncate -s 60 putty-dos.exe", timeout=120)
    check("Windows programs downloaded", code == 0, text)
    windows = lambda name: vm.until(lambda: vm.run(f"pgrep -x {name}")[0] == 0, 240, 2)
    download("7z2501.exe"); time.sleep(5); vm.shot("7zip-1-question"); vm.keys("ret"); time.sleep(5); vm.shot("7zip-2-first-time")
    check("a Windows installer runs", windows("7z2501.exe")); time.sleep(10); vm.shot("7zip-3-installer")
    vm.keys("ret"); entry = "~/.local/share/applications/wine/Programs/7-Zip"
    check("a Windows installer adds its app to Start", vm.until(has(f"ls {entry}/*Manager.desktop"), 40), user("ls -R ~/.local/share/applications")[1])
    time.sleep(2); vm.keys("ret"); time.sleep(3)
    vm.keys("meta_l", "spc"); time.sleep(3); vm.type("7-zip file"); time.sleep(3); vm.shot("start-7zip"); vm.keys("ret")
    check("an installed Windows app starts from Start", windows("7zFM.exe")); time.sleep(8); vm.shot("app-7zip"); vm.keys("alt", "f4"); time.sleep(2)
    vm.until(has("grep -q TrayNotify ~/.wine/user.reg"), 60, 2)  # Wine saves its registry now and then.
    check("installers like Discord's find what they expect", has("grep -q TrayNotify ~/.wine/user.reg")())
    check("Wine does not take over other files", not has("ls ~/.local/share/applications/wine-extension-*")(), user("ls ~/.local/share/applications")[1])
    download("putty.exe"); time.sleep(5); vm.keys("ret")
    check("a 64-bit Windows program runs", windows("putty.exe")); time.sleep(6); vm.shot("app-putty"); vm.run("pkill -x putty.exe"); time.sleep(1)
    download("putty-dos.exe"); time.sleep(4); vm.shot("dos-program"); vm.keys("esc")
    check("a broken Windows program is explained", vm.run("pgrep -x putty-dos.exe")[0] != 0)
    for name, process in (("photo.png", "loupe"), ("song.wav", "amberol")):
        download(name); time.sleep(8); vm.shot(name)
        check(f"{name} opens in {process}", vm.run(f"pgrep -x {process}")[0] == 0); vm.run(f"pkill -x {process}")
    vm.run("pkill -f breteus-file[s]"); time.sleep(1)

    # Started from the Start menu, by name.
    for name, process in (("sudoku", "gnome-sudok[u]"), ("keepassxc", "bin/keepassx[c]"), ("calculator", "gnome-calculato[r]"), ("vlc", "bin/vl[c]")):
        vm.keys("meta_l", "spc"); time.sleep(1.5); vm.type(name); time.sleep(1.5); vm.shot(f"start-{name}"); vm.keys("ret")
        running = lambda: vm.run(f"pgrep -f '{process}'")[0] == 0
        opened = vm.until(running, 30); time.sleep(8); vm.shot(f"app-{name}")
        check(f"{name} opens and stays open", opened and running())
        vm.keys("alt", "f4"); time.sleep(2)

    # The same request that Settings > Users sends; root needs no password prompt.
    request = json.dumps({"op": "add_user", "name": "kim", "password": "second user 26", "admin": False})
    client = "import socket,sys\ns=socket.socket(socket.AF_UNIX);s.connect('/run/breteus/daemon.sock');s.sendall(sys.stdin.buffer.read()+b'\\n')\nfor l in s.makefile(): print(l,end='')"
    text = vm.run(f"python3 -c \"{client}\" 2>&1", stdin=request)[1]
    check("a second user can be added", vm.run("test \"$(stat -c %U /home/kim)\" = kim")[0] == 0, text)

    failed = vm.run("systemctl --failed --plain --no-legend")[1] + user("systemctl --user --failed --plain --no-legend")[1]
    check("no failed services", not failed, failed)
    dumps = vm.run("journalctl -b --no-pager | grep -v guest-exec | grep -iE 'segfault|core-dump|panicked|dumped core|oom-kill'")[1]
    check("no crashes in the journal", not dumps, dumps)
except Exception as e:
    check("test run completed", False, repr(e))
    try: vm.shot("99-failure")
    except Exception: pass
finally:
    vm.close()
print(f"screenshots in {a.out}")
sys.exit(bool(bad))
