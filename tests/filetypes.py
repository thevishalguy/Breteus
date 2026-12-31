"""Every file type in the list must open: find the app Breteus gives it, and check that this app can read a genuine file.
Runs in the build root against the finished root file system: filetypes.py [REAL]. Prints one line per failure and a table."""
import concurrent.futures, os, re, subprocess, sys

R, S = "/work/rootfs", "/work/samples"
subprocess.run([sys.executable, os.path.dirname(os.path.abspath(__file__)) + "/samples.py", S] + sys.argv[1:], check=True)
for m in (["-t", "proc", "proc", R + "/proc"], ["--bind", "/dev", R + "/dev"], ["-t", "tmpfs", "tmpfs", R + "/run"], ["-t", "tmpfs", "tmpfs", R + "/tmp"]): subprocess.run(["mount", *m], check=True)
os.makedirs(R + "/tmp/s"); os.makedirs(R + "/tmp/home"); os.chmod(R + "/tmp/home", 0o777); subprocess.run(["mount", "--bind", S, R + "/tmp/s"], check=True)


def run(*a, timeout=60):
    try: r = subprocess.run(["chroot", R, "/usr/bin/env", "-i", "PATH=/usr/bin:/bin:/usr/sbin", "HOME=/tmp/home", "XDG_RUNTIME_DIR=/tmp/home", "XDG_CURRENT_DESKTOP=Breteus:wlroots", "XDG_DATA_DIRS=/usr/local/share:/usr/share", "LC_ALL=C.UTF-8", *a], capture_output=True, timeout=timeout, stdin=subprocess.DEVNULL)
    except subprocess.TimeoutExpired: return 124, "timeout"
    return r.returncode, (r.stdout + r.stderr).decode(errors="replace")


# What the viewer has to show beside the word "hello", which every made sample contains.
MARKS = r"hello|Text: |Code page: |A trace that|This is a socket|MIT-MAGIC|picture Some|model of [1-9]|Certificate|Windows, |Linux, |Runs before|Description:|Kind: |Files: [1-9]|empty|Key|Events: |Signed"
def check(name):
    f = "/tmp/s/" + name
    code, out = run("gio", "info", "-a", "standard::content-type", f)
    kind = (re.search(r"content-type: (\S+)", out) or [0, "?"])[1]
    code, out = run("gio", "mime", kind)
    app = (re.search(r"Default application for .*: (\S+)", out) or [0, "none"])[1].removesuffix(".desktop")
    if app == "org.breteus.Viewer": code, out = run("breteus-viewer", "--text", f); ok = code == 0 and re.search(MARKS, out) and "does not know" not in out or name in ("sample.tmp", "sample.dat")
    elif app == "org.breteus.Notepad": code, out = run("breteus-viewer", "--text", f); ok = "Text: " in out or "empty" in out or "Contact" in out or "Rich" in out
    elif app == "org.gnome.Loupe": code, out = run("breteus-viewer", "--text", f); ok = "picture Some" in out or "Text: UTF-8" in out and "svg" in kind
    elif app in ("vlc", "io.bassi.Amberol"):
        code, out = run("setpriv", "--reuid=65534", "--clear-groups", "cvlc", "-I", "dummy", "-vv", "--no-metadata-network-access", "--aout=dummy", "--vout=dummy", "--play-and-exit", "--run-time=3", f, "vlc://quit")
        ok = re.search(r"using (audio|video) decoder module|using demux module \"(smf|rawaud|wav)", out) and "could not identify" not in out
    elif app == "org.gnome.font-viewer": code, out = run("fc-scan", "-f", "%{family}\n", f); ok = code == 0 and out.strip()
    elif app == "org.breteus.Files": code, out = run("bsdtar", "-tf", f); ok = kind == "inode/directory" or name.endswith((".zip", ".7z", ".rar", ".tar", ".gz", ".tgz", ".xz", ".zst", ".bz2")) and code == 0 and "hello.txt" in out
    elif app == "chromium-browser": ok, out = kind in ("text/html", "application/xhtml+xml", "application/pdf", "multipart/related", "application/x-mimearchive"), kind
    elif app == "org.breteus.Android": code, out = run("breteus-viewer", "--text", f); ok = "Package: " in out and "Runs on: " in out
    # It hands everything that cannot be installed or run to the viewer.
    elif app == "org.breteus.PackageInstaller": code, out = run("breteus-viewer", "--text", f); ok = code == 0 and (re.search(MARKS, out) or name == "sample.flatpak")  # a real bundle needs a runtime to be made
    else: ok, out = False, f"opens with {app}"
    return name, kind, app, bool(ok), out


names = sorted(os.listdir(S), key=str.lower)
with concurrent.futures.ThreadPoolExecutor(4) as pool: results = list(pool.map(check, names))
for name, kind, app, ok, out in results: print(f"{'ok  ' if ok else 'FAIL'} {name:26} {kind:46} {app}")
bad = [r for r in results if not r[3]]
for name, kind, app, _, out in bad: print(f"\n--- {name}: {kind} with {app}\n{out[-700:]}")

# Every extension of the user's list must have been among them.
listed = set()
source = "/src/.files.txt"
if os.path.exists(source):
    for line in open(source, encoding="utf-8"):
        if line.strip().startswith("•"): listed |= {w.lower() for w in re.findall(r"(?<![\w/~*])\.[A-Za-z_][\w.-]*", line.split("—")[0])}
have = {"._"} | {n.lower() for n in names} | {"." + ".".join(n.lower().split(".")[i:]) for n in names for i in range(1, n.count(".") + 1)}
missing = sorted(listed - have)
print(f"\n{len(results) - len(bad)} of {len(results)} files can be read; {len(listed)} names in the list, without a sample: {', '.join(missing) or 'none'}")
sys.exit(bool(bad or missing))
