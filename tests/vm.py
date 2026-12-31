"""Drive a QEMU guest: QMP for keys and screenshots, the standard guest agent for commands. The ISO needs no test hooks."""
import base64, json, os, socket, subprocess, time

KEYS = {" ": "spc", "\n": "ret", "-": "minus", "=": "equal", ".": "dot", "/": "slash", ",": "comma", ";": "semicolon", "'": "apostrophe"}
SHIFTED = {">": "dot", "_": "minus", "|": "backslash", "$": "4", "(": "9", ")": "0", "&": "7", "~": "grave_accent", ":": "semicolon", '"': "apostrophe", "+": "equal", "*": "8", "?": "slash", "{": "bracket_left", "}": "bracket_right", "!": "1", "%": "5", "^": "6", "<": "comma"}


class VM:
    def __init__(self, work, firmware, memory=2048, iso=None, disk=None, video="virtio-vga", extra=(), cpus=1, sleeps=False):
        # QEMU's virtual USB 3 controller and virtio graphics hang when Linux puts them to sleep, which hibernating does too.
        if sleeps: video = "VGA"
        self.work = work
        os.makedirs(work, exist_ok=True)
        self.paths = {n: f"{work}/{n}.sock" for n in ("qmp", "qga")}
        for p in self.paths.values():
            if os.path.exists(p): os.remove(p)
        args = ["qemu-system-x86_64", "-machine", "q35,accel=kvm", "-cpu", "host", "-smp", str(cpus), "-m", str(memory), "-display", "none", "-device", video,
                *([] if sleeps else ["-device", "qemu-xhci", "-device", "usb-tablet", "-device", "usb-kbd"]), "-nic", "user,model=virtio-net-pci", "-audiodev", "none,id=a", "-device", "intel-hda", "-device", "hda-duplex,audiodev=a",
                "-qmp", f"unix:{self.paths['qmp']},server=on,wait=off", "-chardev", f"socket,path={self.paths['qga']},server=on,wait=off,id=qga",
                "-device", "virtio-serial", "-device", "virtserialport,chardev=qga,name=org.qemu.guest_agent.0", "-serial", f"file:{work}/serial.log"]
        if firmware != "bios":
            # "secure" is UEFI with Microsoft's keys enrolled and Secure Boot on.
            code, keys = ("OVMF_CODE_4M.secboot.fd", "OVMF_VARS_4M.ms.fd") if firmware == "secure" else ("OVMF_CODE_4M.fd", "OVMF_VARS_4M.fd")
            subprocess.run(["cp", f"/usr/share/OVMF/{keys}", f"{work}/vars.fd"], check=True)
            if firmware == "secure":
                args[2] += ",smm=on"
                args += ["-global", "driver=cfi.pflash01,property=secure,value=on"]
            args += ["-drive", f"if=pflash,format=raw,readonly=on,file=/usr/share/OVMF/{code}", "-drive", f"if=pflash,format=raw,file={work}/vars.fd"]
        if disk: args += ["-drive", f"file={disk},if=virtio,format=qcow2,cache=unsafe"]
        if iso: args += ["-cdrom", iso, "-boot", "d"]
        args += extra
        self.log = open(f"{work}/qemu.log", "w")
        self.proc = subprocess.Popen(args, stdout=self.log, stderr=subprocess.STDOUT)
        self.started = time.time()
        self.qmp = self._connect(self.paths["qmp"], 10)
        self._read(self.qmp)
        self.command("qmp_capabilities")
        self.qga = None

    def _connect(self, path, timeout):
        end = time.time() + timeout
        while True:
            if self.proc.poll() is not None: raise RuntimeError("QEMU stopped: " + open(f"{self.work}/qemu.log").read())
            try:
                s = socket.socket(socket.AF_UNIX); s.connect(path); s.settimeout(30)
                return s.makefile("rwb", buffering=0), s
            except OSError:
                if time.time() > end: raise
                time.sleep(0.2)

    @staticmethod
    def _read(conn): return json.loads(conn[0].readline())

    def command(self, name, **args):
        self.qmp[0].write(json.dumps({"execute": name, "arguments": args}).encode() + b"\n")
        while True:
            r = self._read(self.qmp)
            if "error" in r: raise RuntimeError(r["error"])
            if "return" in r: return r["return"]

    # ---- what is on the screen ----
    def accent(self, rgb=(0xF5, 0x9E, 0x0B)):
        d = self.pixels()[2]
        return sum(all(abs(d[i + n] - rgb[n]) <= 6 for n in range(3)) for i in range(0, len(d), 3))

    def boot_watch(self):
        """Wait for the login screen's large button. Returns seconds until then, the brightest share of the dark boot, and the splash's accent pixels."""
        bright = splash = shots = 0
        dark = False
        while time.time() - self.started < 120:
            time.sleep(1)
            seconds, accent, d = time.time() - self.started, self.accent(), self.pixels()[2]
            if accent > 8000: return round(seconds), bright, splash
            if accent > 100 and shots < 3: shots += 1; self.shot(f"01-splash-{shots}")
            splash = max(splash, accent)
            lit = sum(d[i] > 90 for i in range(0, len(d), 33)) / (len(d) / 33)
            # Counting starts at the first dark screen: the firmware's own logo is not ours. A lit frame may also be the login screen, caught half drawn.
            dark = dark or lit < 0.001
            if dark and (lit < 0.02 or not self.later(8000)):
                if lit > max(bright, 0.02): self.shot("01-boot-not-dark")
                bright = max(bright, lit)
        return None, bright, splash

    def changed(self, before):
        """Share of the screen that differs from an earlier frame."""
        d = self.pixels()[2]
        return sum(abs(d[i] - before[i]) > 12 for i in range(0, min(len(d), len(before)), 33)) / (len(d) / 33)

    def later(self, accent):
        time.sleep(3)
        return self.accent() > accent

    # ---- guest agent ----
    def agent(self, name, **args):
        self.qga[0].write(json.dumps({"execute": name, "arguments": args}).encode() + b"\n")
        r = self._read(self.qga)
        if "error" in r: raise RuntimeError(r["error"])
        return r["return"]

    def wait_agent(self, timeout=150):
        end = time.time() + timeout
        while time.time() < end:
            try:
                self.qga = self._connect(self.paths["qga"], 5)
                self.qga[1].settimeout(3)
                self.agent("guest-ping")
                self.qga[1].settimeout(60)
                return time.time() - self.started
            except (OSError, ValueError):
                self.qga[1].close()
                if self.proc.poll() is not None: raise RuntimeError("QEMU stopped")
                time.sleep(1)
        raise TimeoutError("the guest agent did not answer")

    def run(self, script, timeout=60, stdin=None):
        """Run a shell script as root; returns (exit code, output)."""
        args = {"path": "/bin/sh", "arg": ["-c", script], "capture-output": True}
        if stdin is not None: args["input-data"] = base64.b64encode(stdin.encode()).decode()
        pid = self.agent("guest-exec", **args)["pid"]
        end = time.time() + timeout
        while time.time() < end:
            s = self.agent("guest-exec-status", pid=pid)
            if s["exited"]:
                text = b"".join(base64.b64decode(s.get(k, "")) for k in ("out-data", "err-data"))
                return s.get("exitcode", -1), text.decode(errors="replace").strip()
            time.sleep(0.2)
        raise TimeoutError(script)

    def user(self, script, name="breteus", **kw):
        """Run inside the user's desktop session, with the environment its services get."""
        quoted = script.replace("'", "'\\''")
        return self.run(f"uid=$(id -u {name}); exec runuser -u {name} -- env HOME=/home/{name} XDG_RUNTIME_DIR=/run/user/$uid DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/$uid/bus sh -c 'set -a; eval \"$(systemctl --user show-environment)\"; set +a; {quoted}'", **kw)

    def until(self, check, timeout=30, every=0.5):
        end = time.time() + timeout
        while time.time() < end:
            if check(): return True
            time.sleep(every)
        return False

    def running(self, name): return self.run(f"pgrep -f '^(/usr/bin/)?{name}( |$)'")[0] == 0

    # ---- input and output ----
    def keys(self, *names, hold=60):
        self.command("send-key", keys=[{"type": "qcode", "data": n} for n in names], **{"hold-time": hold})
        time.sleep(hold / 1000 + 0.05)

    def type(self, text):
        for c in text:
            if c in SHIFTED: self.keys("shift", SHIFTED[c], hold=30)
            elif c.isupper(): self.keys("shift", c.lower(), hold=30)
            else: self.keys(KEYS.get(c, c), hold=30)

    def click(self, x, y, width, height, button="left"):
        move = [{"type": "abs", "data": {"axis": a, "value": int(v * 32767)}} for a, v in (("x", x / width), ("y", y / height))]
        self.command("input-send-event", events=move)
        time.sleep(0.1)
        for down in (True, False):
            self.command("input-send-event", events=[{"type": "btn", "data": {"button": button, "down": down}}])
            time.sleep(0.05)

    def shot(self, name):
        path = f"{self.work}/{name}.png"
        self.command("screendump", filename=path, format="png")
        return path

    def pixels(self):
        """Raw RGB of the screen: (width, height, bytes)."""
        path = f"{self.work}/.frame.ppm"
        self.command("screendump", filename=path)
        data = open(path, "rb").read()
        magic, size, depth, rest = data.split(b"\n", 3)
        w, h = map(int, size.split())
        return w, h, rest

    def close(self):
        if self.proc.poll() is None:
            self.proc.terminate()
            try: self.proc.wait(10)
            except subprocess.TimeoutExpired: self.proc.kill()
        self.log.close()
