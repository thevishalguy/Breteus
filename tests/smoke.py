"""Boot the ISO, log in, use every app, change the theme, check the logs. Prints one line per check; exit code 1 if any failed."""
import argparse, json, re, sys, time
from vm import VM

p = argparse.ArgumentParser()
p.add_argument("firmware", choices=["bios", "uefi", "secure"])
p.add_argument("--iso", required=True)
p.add_argument("--out", required=True)
p.add_argument("--memory", type=int, default=2048)
a = p.parse_args()
results, facts, PASSWORD = [], {}, "smoke test 26"


def check(name, ok, detail=""):
    results.append((name, bool(ok)))
    print(("PASS " if ok else "FAIL ") + name + (f": {detail}" if detail and not ok else ""), flush=True)


def close_to(rgb, want): return all(abs(x - y) <= 6 for x, y in zip(rgb, want))
def count(vm, want, step=7):
    w, h, d = vm.pixels()
    return sum(close_to(d[i:i + 3], want) for i in range(0, len(d), 3 * step))


vm = VM(a.out, a.firmware, a.memory, iso=a.iso)
try:
    # Silent boot: nothing but black and the splash until the login screen.
    seconds, bright, splash = vm.boot_watch()
    check("silent boot (screen stays dark, no text)", bright < 0.02, f"{bright:.1%} of the screen lit")
    check("splash is shown while starting", splash > 100, f"{splash} accent pixels")
    check("login screen", seconds)
    facts["login_seconds"] = seconds
    vm.wait_agent()
    time.sleep(1)
    vm.shot("02-login")
    # The live system asks for a new password twice.
    vm.type(PASSWORD); vm.keys("ret"); vm.type(PASSWORD)
    vm.shot("03-login-typed")
    vm.keys("ret")
    check("password set, desktop started", vm.until(lambda: vm.running("breteus-shell"), 40), vm.run("journalctl -b -u greetd -n 20 --no-pager")[1])
    if not vm.running("breteus-shell"): raise RuntimeError("no desktop to test")
    facts["desktop_seconds"] = round(time.time() - vm.started)
    time.sleep(8)
    vm.shot("04-desktop")
    check("shell units", vm.user("systemctl --user is-active breteus-shell breteus-polkit breteus-session.target")[0] == 0, vm.user("systemctl --user status breteus-shell breteus-polkit --no-pager -n 15")[1])

    check("administrator prompts are registered", "breteus-dialog" in vm.run("busctl --system list --no-pager")[1])

    vm.keys("meta_l"); time.sleep(1.5); vm.shot("05-start"); vm.keys("esc"); time.sleep(0.5)
    time.sleep(20)
    mem = dict(re.findall(r"^(\w+):\s+(\d+)", vm.run("cat /proc/meminfo")[1], re.M))
    facts["idle_used_mb"] = (int(mem["MemTotal"]) - int(mem["MemAvailable"])) // 1024
    facts["idle_top"] = vm.run("ps -eo rss=,comm= --sort=-rss | head -12")[1].splitlines()
    facts["idle_shmem_mb"] = int(mem["Shmem"]) // 1024
    check("idle memory at most 450 MB", facts["idle_used_mb"] <= 450, f"{facts['idle_used_mb']} MB")
    # Files are read ahead for a while after login; idle begins when that has ended.
    check("reading ahead ends", vm.until(lambda: vm.user("systemctl --user show -p ExecMainExitTimestampMonotonic --value breteus-preload.service")[1] != "0", 90, 2))
    time.sleep(5)
    ticks = "awk '/LOC:/{print $2}' /proc/interrupts"
    facts["idle_timer_per_second"] = int(vm.run(f"a=$({ticks}); sleep 10; echo $(( ($({ticks}) - a) / 10 ))")[1])
    check("the processor sleeps while idle", facts["idle_timer_per_second"] < 200, f"{facts['idle_timer_per_second']} timer interrupts a second")
    check("AppArmor profiles came ready compiled", vm.run("ls /var/cache/apparmor | wc -l")[1] == "1", vm.run("ls /var/cache/apparmor")[1])
    check("VirtualBox machines get the repaired driver", "/updates/breteus/" in vm.run("modinfo -n vboxguest")[1], vm.run("modinfo -n vboxguest")[1])

    # Every app, opened the way a person does: Super+Space, name, Enter.
    for title, process in [("terminal", "breteus-terminal"), ("settings", "breteus-settings"), ("task manager", "breteus-taskmgr"), ("notepad", "breteus-notepad"), ("files", "breteus-files"), ("voice recorder", "breteus-recorder"), ("file viewer", "breteus-viewer"), ("calculator", "breteus-calculator"), ("android", "breteus-android"), ("vpn", "breteus-vpn"), ("camera", "snapshot"), ("chromium", "/usr/lib/chromium/chromium")]:
        empty = vm.pixels()[2]
        vm.keys("meta_l", "spc"); time.sleep(1.2); vm.type(title); time.sleep(1.2)
        if title == "terminal": vm.shot("06-search")
        vm.keys("ret")
        opened = vm.until(lambda: vm.running(process), 25)
        # The process alone does not prove that it drew a window, and keys pressed before that would miss it.
        opened = opened and vm.until(lambda: vm.changed(empty) > (0.15 if "chromium" in process else 0.02), 40)
        time.sleep(3)
        vm.shot(f"07-{title.replace(' ', '-')}")
        check(f"{title} opens and stays open", opened and vm.running(process))
        if "chromium" in process and opened:
            mem = dict(re.findall(r"^(\w+):\s+(\d+)", vm.run("cat /proc/meminfo")[1], re.M))
            facts["chromium_used_mb"] = (int(mem["MemTotal"]) - int(mem["MemAvailable"])) // 1024
        if title == "terminal" and opened:
            vm.type("uname -r > /tmp/smoke-terminal\n"); time.sleep(1); vm.type("clear; seq 100 130; ls /no-such-file /no-such-file-2\n"); time.sleep(2); vm.type("typed text is white")
            time.sleep(1); vm.shot("08-terminal-colours")
            colours = {n: count(vm, c, 1) for n, c in (("output", (0x10, 0xB9, 0x81)), ("errors", (0xF8, 0x71, 0x71)), ("input", (0xF5, 0xF5, 0xF4)))}
            check("terminal: green output, red errors, white input", all(v > 60 for v in colours.values()), str(colours))
            vm.keys("ctrl", "c"); vm.user("wl-copy pasted >/dev/null 2>&1"); time.sleep(0.5)
            vm.type("echo "); vm.keys("ctrl", "v"); time.sleep(0.5); vm.type(" > /tmp/smoke-paste\n"); time.sleep(1)
            check("terminal pastes with Ctrl+V", vm.run("cat /tmp/smoke-paste")[1] == "pasted", vm.run("cat /tmp/smoke-paste")[1])
            vm.type("clear; fastfetch\n"); time.sleep(3)
            vm.shot("08-terminal-output")
            check("terminal runs commands", vm.run("cat /tmp/smoke-terminal")[1] == vm.run("uname -r")[1])
        vm.keys("alt", "f4"); time.sleep(1)
        if title == "terminal": vm.until(lambda: not vm.running(process), 5)
        # Alt+F4 only closed its question; the app would cover the next one.
        if title == "camera": vm.run("pkill -u breteus snapshot"); time.sleep(1)
    empty = vm.pixels()[2]
    vm.keys("meta_l", "r"); time.sleep(1.5); vm.type("notepad\n")
    check("Super+R runs what is typed", vm.until(lambda: vm.running("breteus-notepad") and vm.changed(empty) > 0.05, 25))
    vm.keys("alt", "f4"); vm.until(lambda: not vm.running("breteus-notepad"), 10)
    def daemon(**request):
        program = "import socket,sys;s=socket.socket(socket.AF_UNIX);s.connect('/run/breteus/daemon.sock');s.sendall(sys.stdin.read().encode()+b'\\n');print(s.makefile().read())"
        return vm.run(f'python3 -c "{program}"', stdin=json.dumps(request))[1]
    reply = daemon(op="set_power_profile", profile="performance") + vm.run("cat /var/lib/breteus/power-profile")[1]
    check("Performance power profile", '"done"' in reply and reply.endswith("performance"), reply)
    recorded = int(vm.run("wc -l < /run/breteus/history.jsonl")[1] or 0)
    check("Task Manager's history is recorded", recorded >= 5, f"{recorded} points")
    # Firewall: a rule reaches the kernel, is listed, and goes again.
    rule = {"allow": True, "incoming": True, "ports": "4242", "protocol": "tcp", "address": "10.0.2.0/24", "name": "Smoke test"}
    added = daemon(op="add_firewall_rule", rule=rule); kernel = vm.run("nft list ruleset; iptables-save 2>/dev/null")[1]
    state = json.loads(json.loads(daemon(op="firewall").splitlines()[0])["data"])
    check("firewall rule is applied and listed", '"done"' in added and "4242" in kernel and state["enabled"] and [r for _, r in state["rules"]] == [rule], added + str(state["rules"]))
    if state["rules"]: daemon(op="remove_firewall_rule", line=state["rules"][0][0])
    check("firewall rule can be removed", "4242" not in vm.run("ufw show added; iptables-save 2>/dev/null; nft list ruleset")[1])

    # Forwarding rules, as Android's setup makes them, have a grammar of their own.
    vm.run("ufw route allow in on waydroid0 comment 'Network for Android'"); reply = daemon(op="reset_firewall")
    check("firewall reset clears every rule and leaves it on", '"done"' in reply and "waydroid0" not in vm.run("ufw show added")[1] and "Status: active" in vm.run("ufw status")[1], reply)

    # Workspaces: a new one, a window on it, and the window survives when the workspace is removed.
    spaces = lambda: vm.user("grep -o 'workspaces = [0-9]*' ~/.config/breteus/theme.toml")[1]
    vm.user("gapplication action org.breteus.Shell minimize-all"); time.sleep(2)
    empty = vm.pixels()[2]
    vm.keys("ctrl", "meta_l", "d"); time.sleep(3)
    five = spaces(); vm.user("systemd-run --user --quiet breteus-notepad"); vm.until(lambda: vm.changed(empty) > 0.05, 20); time.sleep(2)
    vm.keys("ctrl", "meta_l", "left"); time.sleep(2); away = vm.changed(empty)
    vm.keys("ctrl", "meta_l", "right"); time.sleep(2); vm.keys("meta_l", "tab"); time.sleep(3); vm.shot("08-workspaces"); vm.keys("esc"); time.sleep(1)
    vm.keys("ctrl", "meta_l", "f4"); time.sleep(4)
    four, back = spaces(), vm.changed(empty); vm.shot("08-workspace-removed")
    check("workspaces can be added and removed", five.endswith("5") and four.endswith("4"), f"{five}, {four}")
    check("windows of a removed workspace move to the one beside it", away < 0.05 < back and vm.running("breteus-notepad"), f"{away:.2f} away, {back:.2f} back")
    vm.keys("alt", "f4"); time.sleep(2)
    check("Alt+F4 closes the window in use", not vm.running("breteus-notepad"))
    empty = vm.pixels()[2]
    vm.keys("alt", "f4"); vm.until(lambda: vm.changed(empty) > 0.1, 10); time.sleep(1); vm.shot("08-power"); shown = vm.changed(empty); vm.keys("esc"); time.sleep(1.5)
    check("Alt+F4 without a window offers to shut down", shown > 0.1 and vm.changed(empty) < 0.05, f"{shown:.2f}")

    # Several apps at once must not push the clock off the bar.
    for app in ("breteus-files", "breteus-notepad", "breteus-settings", "breteus-taskmgr", "breteus-terminal"): vm.user(f"systemd-run --user --quiet {app}")
    vm.until(lambda: vm.running("breteus-taskmgr") and vm.running("breteus-files"), 20); time.sleep(5)
    vm.shot("08-many-apps")
    vm.run("pkill -u breteus breteus-setting; pkill -u breteus breteus-taskmgr; pkill -u breteus breteus-notepad")
    vm.run("pkill -u breteus chromium; pkill breteus-files; pkill breteus-terminal"); time.sleep(1)

    # The Night Light and Focus Mode buttons of the Control Center.
    def warmth():
        d = vm.pixels()[2]
        return (sum(d[0::303]) - sum(d[2::303])) / len(d[0::303])
    def button(x): vm.keys("meta_l", "a"); time.sleep(2.5); vm.click(x, 408, 1280, 800); time.sleep(2.5); vm.keys("esc"); time.sleep(1.5)
    def alert(text, urgency): vm.user(f"gdbus call --session --dest org.freedesktop.Notifications --object-path /org/freedesktop/Notifications --method org.freedesktop.Notifications.Notify Test 0 '' '{text}' '' '[]' \"{{'urgency': <byte {urgency}>}}\" 5000"); time.sleep(1.5)
    normal = warmth(); button(1151); warm = warmth(); vm.shot("08-night-light")
    vm.user("systemd-run --user --quiet breteus-notepad"); time.sleep(5); vm.type("under the film"); vm.keys("ctrl", "a"); vm.keys("ctrl", "c"); time.sleep(1); typed = vm.user("wl-paste -n")[1]; vm.run("pkill -u breteus breteus-notepad"); time.sleep(1)
    button(1151); again = warmth()
    check("night light warms the screen and goes away", warm > normal + 5 and abs(again - normal) < 2, f"{normal:.1f}, {warm:.1f}, {again:.1f}")
    check("apps work under the night light", typed == "under the film", typed)
    empty = vm.pixels()[2]; alert("Shown", 1); shown = vm.changed(empty); button(970); cleared = vm.changed(empty)
    alert("Muted", 1); muted = vm.changed(empty); alert("Urgent", 2); vm.shot("08-focus-mode"); urgent = vm.changed(empty)
    time.sleep(1); vm.keys("meta_l", "n"); time.sleep(2); vm.shot("08-focus-list"); vm.keys("esc"); button(970)
    check("focus mode hides alerts, except urgent ones", muted < 0.01 < min(shown, urgent) and cleared < 0.01, f"{shown:.3f} shown, {cleared:.3f} cleared, {muted:.3f} muted, {urgent:.3f} urgent")

    # Game Bar: the panel, a recording and a screenshot, all by their keys.
    empty = vm.pixels()[2]; vm.keys("meta_l", "g"); shown = vm.until(lambda: vm.changed(empty) > 0.3, 15); time.sleep(4); vm.shot("08-game-bar"); vm.keys("esc")
    check("game bar opens and ends when closed", shown and vm.until(lambda: not vm.running("breteus-gamebar"), 10))
    vm.user("systemd-run --user --quiet breteus-taskmgr"); time.sleep(4)
    vm.keys("meta_l", "alt", "r"); started = vm.until(lambda: vm.run("ls /home/breteus/Videos/Captures/*.mp4")[0] == 0, 15); time.sleep(12); vm.keys("meta_l", "alt", "r")  # The file is there before the sound device has woken up.
    ended = vm.until(lambda: not vm.running("breteus-gamebar"), 25); vm.shot("08-recorded")
    # The film's length from its header, and the kinds of its tracks.
    film = vm.run("""python3 -c "import glob, struct; d = open(glob.glob('/home/breteus/Videos/Captures/*.mp4')[0], 'rb').read(); i = d.rindex(b'mvhd') + 4; scale, length = struct.unpack('>II', d[i + 12:i + 20]); print(round(length / scale, 1), b'avc1' in d, b'mp4a' in d)" """)[1]
    check("a recording has picture and sound for its whole time", started and ended and re.fullmatch(r"(\d+\.\d) True True", film) and 7 <= float(film.split()[0]) <= 16, film)
    vm.keys("meta_l", "alt", "print"); vm.until(lambda: vm.run("ls /home/breteus/Pictures/screenshot-*.png")[0] == 0, 10); time.sleep(2)
    picture = vm.run("file /home/breteus/Pictures/screenshot-*.png")[1]
    check("a screenshot is saved and on the clipboard", "1280 x 800" in picture and "image/png" in vm.user("wl-paste -l")[1], picture)
    vm.run("pkill -u breteus breteus-taskmgr"); time.sleep(1)

    # Theme: the running shell must follow the file.
    before = count(vm, (0x3B, 0x82, 0xF6))
    vm.user("mkdir -p ~/.config/breteus; printf '[appearance]\\naccent = \"#3B82F6\"\\nwallpaper = \"/usr/share/backgrounds/breteus/grid.png\"\\nscrim = 0.0\\n' > ~/.config/breteus/theme.toml")
    time.sleep(3)
    vm.keys("meta_l"); time.sleep(1.5)
    after = count(vm, (0x3B, 0x82, 0xF6))
    vm.shot("09-blue-accent")
    vm.keys("esc"); time.sleep(1)
    amber = count(vm, (0xF5, 0x9E, 0x0B))
    vm.shot("10-grid-wallpaper")
    check("accent changes live", after > before + 20, f"{before} then {after} accent pixels")
    check("wallpaper changes live", amber > 200, f"{amber} pixels of the new wallpaper's block")

    # Lock, wrong password, right password.
    vm.keys("meta_l", "l"); locked = vm.until(lambda: vm.running("breteus-greeter --lock"), 10); time.sleep(3)
    vm.shot("11-lock"); vm.type("wrong"); vm.keys("ret"); time.sleep(3)
    still = vm.running("breteus-greeter --lock"); vm.shot("12-lock-wrong")
    vm.type(PASSWORD); vm.keys("ret")
    check("lock screen refuses a wrong password and opens with the right one", locked and still and vm.until(lambda: not vm.running("breteus-greeter --lock"), 10))

    failed = vm.run("systemctl --failed --plain --no-legend")[1]
    check("no failed system services", not failed, failed)
    failed = vm.user("systemctl --user --failed --plain --no-legend")[1]
    check("no failed user services", not failed, failed)
    crit = vm.run("journalctl -b -p crit --no-pager -o short-monotonic | grep -v '^-- '")[1]
    check("no critical journal entries", not crit, crit)
    dumps = vm.run("journalctl -b --no-pager | grep -v guest-exec | grep -iE 'segfault|core-dump|panicked|dumped core'")[1]
    check("no crashes in the journal", not dumps, dumps)
    facts["errors"] = vm.run("journalctl -b -p err --no-pager -o cat | sort | uniq -c | sort -rn | head -40")[1].splitlines()
    facts["breteus_log"] = vm.run("journalctl -b --no-pager -o short-monotonic | grep -iE 'breteus|labwc|greetd|portal' | tail -60")[1].splitlines()
    check("firewall on", "Status: active" in vm.run("ufw status")[1], vm.run("ufw status")[1])
    profiles = int(vm.run("wc -l < /sys/kernel/security/apparmor/profiles")[1] or 0)
    if a.firmware == "secure": check("Secure Boot on", "enabled" in vm.run("mokutil --sb-state")[1], vm.run("mokutil --sb-state")[1])
    check("AppArmor on with its profiles loaded", profiles > 100, f"{profiles} profiles")
    check("Flathub registered", "flathub" in vm.run("flatpak remotes")[1])
    facts["boot"] = vm.run("systemd-analyze")[1]
except Exception as e:  # report and still write the results
    check("test run completed", False, repr(e))
    try: vm.shot("99-failure")
    except Exception: pass
finally:
    vm.close()
    facts["firmware"] = a.firmware; facts["memory_mb"] = a.memory
    json.dump({"results": results, "facts": facts}, open(f"{a.out}/result.json", "w"), indent=1)
bad = sum(not ok for _, ok in results)
print(f"{len(results) - bad} passed, {bad} failed; screenshots in {a.out}")
sys.exit(bool(bad))
