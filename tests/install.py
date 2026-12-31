"""Install Breteus from the ISO to an empty virtual disk, then start that disk and log in, on BIOS and UEFI firmware."""
import argparse, json, subprocess, sys, time
from vm import VM

p = argparse.ArgumentParser()
p.add_argument("--iso", required=True)
p.add_argument("--out", required=True)
p.add_argument("--start-only", action="store_true", help="reuse the disk of an earlier run")
a = p.parse_args()
PASSWORD, bad = "installed 26", 0
disk = f"{a.out}/disk.qcow2"


def check(name, ok, detail=""):
    global bad
    bad += not ok
    print(("PASS " if ok else "FAIL ") + name + (f": {detail}" if detail and not ok else ""), flush=True)


if not a.start_only:
    subprocess.run(["mkdir", "-p", a.out], check=True)
    subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", disk, "24G"], check=True)
    vm = VM(f"{a.out}/live", "uefi", 2048, iso=a.iso, disk=disk)
    try:
        vm.wait_agent()
        vm.until(lambda: vm.run("test -S /run/breteus/daemon.sock")[0] == 0)
        # The same request the installer window sends; root needs no password prompt.
        request = json.dumps({"op": "install_to_disk", "disk": "/dev/vda", "hostname": "testbox", "username": "sam", "password": PASSWORD})
        client = "import socket,sys\ns=socket.socket(socket.AF_UNIX);s.connect('/run/breteus/daemon.sock');s.sendall(sys.stdin.buffer.read()+b'\\n')\nfor l in s.makefile(): print(l,end='')"
        start = time.time()
        code, text = vm.run(f"python3 -c \"{client}\" 2>&1", timeout=900, stdin=request)
        check(f"installs in {time.time() - start:.0f} s", '"type":"done"' in text, text[-3000:])
        open(f"{a.out}/install.log", "w").write(text)
    finally:
        vm.close()

for firmware in ("bios", "uefi", "secure"):
    vm = VM(f"{a.out}/{firmware}", firmware, 2048, disk=disk, sleeps=firmware == "bios")
    try:
        ready, bright, splash = vm.boot_watch()
        check(f"{firmware}: silent boot with the splash", bright < 0.02 and splash > 100, f"{bright:.1%} lit, {splash} accent pixels")
        vm.wait_agent()
        time.sleep(1)
        vm.shot("1-login")
        vm.type(PASSWORD); vm.keys("ret")
        check(f"{firmware}: installed system logs in", ready and vm.until(lambda: vm.running("breteus-shell"), 40))
        time.sleep(8)
        vm.shot("2-desktop")
        check(f"{firmware}: is the installed disk", vm.run("findmnt -no SOURCE /; hostname")[1].split() == ["/dev/vda3", "testbox"], vm.run("findmnt -no SOURCE /; hostname")[1])
        check(f"{firmware}: small machine got its swap file", "/swapfile" in vm.run("swapon --noheadings")[1], vm.run("swapon")[1])
        check(f"{firmware}: no failed services", not vm.run("systemctl --failed --plain --no-legend")[1], vm.run("systemctl --failed --plain --no-legend")[1])
        if firmware == "bios":
            # Two people at once: the second one logs in beside the first, who then comes back to the same session.
            client = "import socket,sys\ns=socket.socket(socket.AF_UNIX);s.connect('/run/breteus/daemon.sock');s.sendall(sys.stdin.buffer.read()+b'\\n')\nfor l in s.makefile(): print(l,end='')"
            ask = lambda **r: vm.run(f"python3 -c \"{client}\" 2>&1", stdin=json.dumps(r))[1]
            who = lambda: vm.run("loginctl list-sessions --no-legend | awk '$4 == \"seat0\" {print $3}' | sort | tr '\\n' ' '")[1]
            shell = vm.run("pgrep -u sam breteus-shell")[1]
            made = ask(op="add_user", name="kim", password=PASSWORD, admin=False)
            vm.user("systemd-run --user --quiet breteus-greeter --lock", name="sam"); time.sleep(3)
            switched = ask(op="switch_user"); time.sleep(8); vm.shot("3-switch")
            vm.type(PASSWORD); vm.keys("ret")
            both = vm.until(lambda: vm.run("pgrep -u kim breteus-shell")[0] == 0, 40); time.sleep(6); vm.shot("4-second-user")
            check("bios: a second user logs in beside the first", both and "done" in made + switched and vm.run("pgrep -u sam breteus-shell")[1] == shell, made + switched + who())
            vm.user("systemd-run --user --quiet breteus-greeter --lock", name="kim"); time.sleep(3)
            ask(op="switch_user"); time.sleep(8); vm.shot("5-switch-back")
            vm.type(PASSWORD); vm.keys("ret"); time.sleep(6); vm.shot("6-first-user")
            check("bios: the first user returns to the open session", vm.run("cat /sys/class/tty/tty0/active")[1] == "tty1" and vm.run("pgrep -u sam breteus-shell")[1] == shell and not vm.run("pgrep -u sam breteus-greeter")[1], vm.run("cat /sys/class/tty/tty0/active; pgrep -af greeter")[1])
            vm.run("loginctl terminate-user kim"); time.sleep(3)
            # Hibernate: the computer goes off, and the next start brings back the same programs.
            before = vm.run("cat /proc/sys/kernel/random/boot_id; pgrep -u sam breteus-shell")[1]
            vm.user("systemd-run --user --quiet breteus-notepad", name="sam"); time.sleep(4)
            vm.run("systemd-run --on-active=2 systemctl hibernate")
            end = time.time() + 90
            while vm.proc.poll() is None and time.time() < end: time.sleep(1)
            check("bios: hibernating turns the computer off", vm.proc.poll() is not None)
            vm.close()
            vm = VM(f"{a.out}/{firmware}", firmware, 2048, disk=disk, sleeps=firmware == "bios")
            vm.wait_agent(); time.sleep(5); vm.shot("7-resumed")
            after = vm.run("cat /proc/sys/kernel/random/boot_id; pgrep -u sam breteus-shell")[1]
            check("bios: starting again brings everything back", before == after and vm.running("breteus-notepad"), f"{before} / {after}")
        check(f"{firmware}: keyring unlocked at login", vm.user("busctl --user call org.freedesktop.secrets /org/freedesktop/secrets/collection/login org.freedesktop.DBus.Properties Get ss org.freedesktop.Secret.Collection Locked", name="sam")[1] == "v b false",
              vm.user("busctl --user tree org.freedesktop.secrets", name="sam")[1])
    except Exception as e:
        check(f"{firmware}: start", False, repr(e)); vm.shot("9-failure")
    finally:
        vm.close()
sys.exit(bool(bad))
