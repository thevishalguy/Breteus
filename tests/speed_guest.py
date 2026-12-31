"""Runs inside Breteus, in the desktop session: idle load, memory, and seconds until each app shows its window. Prints JSON."""
import json, os, re, signal, subprocess, sys, time

PASSWORD = sys.argv[1]
APPS = [("Terminal", "breteus-terminal"), ("Files", "breteus-files"), ("Settings", "breteus-settings"), ("Notepad", "breteus-notepad"), ("Task Manager", "breteus-taskmgr"), ("Chrome", "google-chrome-stable --no-first-run")]


def sh(cmd): return subprocess.run(cmd, shell=True, capture_output=True, text=True).stdout.strip()
def root(cmd): return subprocess.run(["sudo", "-S", "-p", "", "sh", "-c", cmd], input=PASSWORD + "\n", capture_output=True, text=True).stdout.strip()
def cpu():
    v = [int(x) for x in open("/proc/stat").readline().split()[1:9]]
    return sum(v), v[3] + v[4], v[7]
def processes():
    out = {}
    for p in filter(str.isdigit, os.listdir("/proc")):
        try: name, rest = re.match(r"\d+ \((.*)\) (.*)", open(f"/proc/{p}/stat").read(), re.S).groups()
        except (OSError, AttributeError): continue
        f = rest.split(); out[f"{name}:{p}"] = int(f[11]) + int(f[12])
    return out
def memory():
    m = {k: int(v) // 1024 for k, v in re.findall(r"^(\w+):\s+(\d+)", open("/proc/meminfo").read(), re.M)}
    return {"used": m["MemTotal"] - m["MemAvailable"], "total": m["MemTotal"], "swap": m["SwapTotal"] - m["SwapFree"], "shmem": m["Shmem"]}
def idle(seconds):
    a, pa = cpu(), processes(); time.sleep(seconds); b, pb = cpu(), processes()
    busy = 100 * (1 - (b[1] - a[1]) / (b[0] - a[0]))
    top = sorted(((v - pa.get(k, 0), k) for k, v in pb.items()), reverse=True)[:8]
    return {"busy_percent": round(busy, 1), "steal": b[2] - a[2], "top_ticks": [f"{k} {v}" for v, k in top if v]}


def window(cmd, limit=60):
    """Seconds from starting a program to the first picture in its window."""
    start = time.time()
    p = subprocess.Popen(cmd, shell=True, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, env={**os.environ, "WAYLAND_DEBUG": "client"}, start_new_session=True)
    os.set_blocking(p.stderr.fileno(), False)
    text, roles, shown = "", set(), None
    while time.time() - start < limit and shown is None:
        time.sleep(0.01)
        chunk = p.stderr.read()
        if not chunk: continue
        lines = (text + chunk.decode(errors="replace")).split("\n"); text = lines.pop()
        for l in lines:
            if m := re.search(r"get_xdg_surface\(new id xdg_surface[#@]\d+, wl_surface[#@](\d+)", l): roles.add(m[1])
            if (m := re.search(r"wl_surface[#@](\d+)\.attach\(wl_buffer", l)) and m[1] in roles: shown = time.time() - start; break
    time.sleep(1.5)
    extra = memory()
    os.killpg(p.pid, signal.SIGTERM)
    try: p.wait(5)
    except subprocess.TimeoutExpired: os.killpg(p.pid, signal.SIGKILL)
    time.sleep(1)
    return (round(shown, 2) if shown else None), extra


def pixels(): return subprocess.run(["grim", "-t", "ppm", "-g", "60,500 200x20", "-"], capture_output=True).stdout
def panel(action):
    """Seconds from the key's command to the panel on screen, opening and closing."""
    before, start = pixels(), time.time()
    subprocess.Popen(["gapplication", "action", "org.breteus.Shell", action])
    while pixels() == before and time.time() - start < 20: pass
    shown = time.time() - start
    time.sleep(1.5)
    subprocess.run(["gapplication", "action", "org.breteus.Shell", action]); time.sleep(1.5)
    return round(shown, 2)


facts = {"kernel_clock": open("/sys/devices/system/clocksource/clocksource0/current_clocksource").read().strip(), "cpus": os.cpu_count(), "boot": sh("systemd-analyze")}
facts["blame"] = sh("systemd-analyze blame --no-pager | head -14").splitlines()
time.sleep(5)
facts["memory"] = memory()
facts["biggest"] = root("for p in /proc/[0-9]*; do n=$(cat $p/comm); awk -v n=\"$n\" '/^Pss:/{printf \"%d %s\\n\", $2/1024, n}' $p/smaps_rollup; done 2>/dev/null | sort -rn | head -28").splitlines()
facts["processes"] = len(processes())
facts["idle"] = idle(10)
facts["start_menu"] = [panel("start") for _ in range(3)]
# "first" is what a person gets after logging in; "cold" has nothing in memory, "warm" everything.
for mode in ("first", "cold", "warm"):
    for name, cmd in APPS[::-1] if mode == "first" else APPS:
        if mode == "cold": root("echo 3 > /proc/sys/vm/drop_caches")
        t, m = window(cmd)
        facts.setdefault(mode, {})[name] = t
        if name == "Chrome": facts["memory_with_chrome"] = m
print(json.dumps(facts, indent=1))
