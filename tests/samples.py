"""Make one genuine file for every extension in the list of file types Breteus must read. Runs in the build root.
Usage: samples.py OUT [REAL]. REAL may hold files from Windows, named sample.EXT; they take the place of the made ones."""
import gzip, io, lzma, os, plistlib, shutil, struct, subprocess, sys, tarfile, zipfile, zlib

out, real = sys.argv[1], (sys.argv[2:] or [None])[0]
R = "/work/rootfs"
os.makedirs(out, exist_ok=True)
path = lambda name: os.path.join(out, name)
def put(name, data): open(path(name), "wb").write(data if isinstance(data, bytes) else data.encode())
def sh(*a, **k): return subprocess.run(a, check=True, capture_output=True, **k).stdout
def inroot(*a, **k): return sh("chroot", R, "/usr/bin/env", "-i", "PATH=/usr/sbin:/usr/bin:/sbin:/bin", "HOME=/tmp", "LC_ALL=C.UTF-8", *a, **k)
utf16 = lambda t: b"\xff\xfe" + t.encode("utf-16-le")
plist = lambda v, f=plistlib.FMT_BINARY: plistlib.dumps(v, fmt=f)

# ---- text ----
TEXT = {
    "bat": "@echo off\r\necho hello\r\n", "cmd": "@echo hello\r\n", "ps1": "Write-Host 'hello'\r\n", "psm1": "function Get-Hello { 'hello' }\r\n", "psd1": "@{ ModuleVersion = '1.0' } # hello\r\n",
    "vbs": "MsgBox \"hello\"\r\n", "vbe": "#@~^DgAAAA==hello==^#~@\r\n", "js": "var hello = 1;\n", "jse": "#@~^DgAAAA==hello==^#~@\r\n", "wsf": "<job><script language=\"VBScript\">' hello</script></job>\r\n", "wsh": "[ScriptFile]\r\nPath=hello.vbs\r\n",
    "msc": "<?xml version=\"1.0\"?><MMC_ConsoleFile><!-- hello --></MMC_ConsoleFile>\r\n", "hta": "<html><HTA:APPLICATION ID=\"hello\"/></html>\r\n", "inf": utf16("[Version]\r\nSignature=\"$Windows NT$\" ; hello\r\n"), "ini": "[hello]\r\na=1\r\n",
    "reg": utf16("Windows Registry Editor Version 5.00\r\n\r\n[HKEY_CURRENT_USER\\hello]\r\n"), "url": "[InternetShortcut]\r\nURL=https://example.com/hello\r\n", "scf": "[Shell]\r\nCommand=2 ; hello\r\n", "theme": "[Theme]\r\nDisplayName=hello\r\n", "log": "2026-01-01 hello\n", "rdp": utf16("full address:s:hello\r\n"),
    "txt": "hello\n", "xml": "<?xml version=\"1.0\"?><hello/>\n", "json": "{\"hello\": 1}\n", "html": "<!DOCTYPE html><html><body>hello</body></html>", "htm": "<!DOCTYPE html><html><body>hello</body></html>",
    "mht": "From: <Saved>\r\nMIME-Version: 1.0\r\nContent-Type: multipart/related; boundary=\"x\"\r\n\r\n--x\r\nContent-Type: text/html\r\n\r\n<html>hello</html>\r\n--x--\r\n", "svg": "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"40\" height=\"40\"><rect width=\"40\" height=\"40\" fill=\"red\"/></svg>",
    "sh": "#!/bin/sh\necho hello\n", "bash": "#!/bin/bash\necho hello\n", "zsh": "#!/bin/zsh\necho hello\n", "csh": "#!/bin/csh\necho hello\n", "ksh": "#!/bin/ksh\necho hello\n", "awk": "BEGIN { print \"hello\" }\n", "sed": "s/a/hello/\n", "c": "int hello(void) { return 0; }\n", "h": "int hello(void);\n", "conf": "hello = 1\n", "cfg": "hello = 1\n",
    "pid": "1234 hello\n", "lock": "hello\n", "lck": "hello\n", "patch": "--- a\n+++ b\n@@ -1 +1 @@\n-x\n+hello\n", "diff": "--- a\n+++ b\n@@ -1 +1 @@\n-x\n+hello\n", "command": "#!/bin/zsh\necho hello\n", "tool": "#!/bin/sh\necho hello\n", "applescript": "display dialog \"hello\"\n", "tbd": "--- !tapi-tbd\ntbd-version: 4\ninstall-name: hello\n...\n",
    "crash": "ProblemType: Crash\nPackage: hello 1.0\n", "ips": "{\"app_name\":\"hello\"}\n{\"x\": 1}\n", "panic": "panic(cpu 0 caller 0x1): hello\n", "mod": "/src/hello.o\n", "symvers": "0x12345678\thello\tvmlinux\tEXPORT_SYMBOL\n", "service": "[Unit]\nDescription=hello\n[Service]\nExecStart=/bin/true\n", "socket": "[Unit]\nDescription=hello\n[Socket]\nListenStream=80\n",
    "timer": "[Unit]\nDescription=hello\n[Timer]\nOnBootSec=1\n", "target": "[Unit]\nDescription=hello\n", "mount": "[Unit]\nDescription=hello\n[Mount]\nWhat=/dev/sda1\n", "automount": "[Unit]\nDescription=hello\n", "device": "[Unit]\nDescription=hello\n", "swap": "[Swap]\nWhat=/hello\n", "path": "[Path]\nPathExists=/hello\n", "slice": "[Unit]\nDescription=hello\n", "scope": "[Unit]\nDescription=hello\n",
    "flatpakrepo": "[Flatpak Repo]\nTitle=hello\nUrl=https://example.com/\n", "desktop": "[Desktop Entry]\nType=Application\nName=hello\nExec=true\n", "directory": "[Desktop Entry]\nType=Directory\nName=hello\n", "rules": "KERNEL==\"hello\", MODE=\"0660\"\n", "dsc": "Format: 3.0 (quilt)\nSource: hello\n", "changes": "Format: 1.8\nSource: hello\n", "buildinfo": "Format: 1.0\nSource: hello\n",
    "list": "deb http://example.com hello main\n", "sources": "Types: deb\nSuites: hello\n", "dpkg-dist": "hello = 1\n", "dpkg-old": "hello = 1\n", "dpkg-new": "hello = 1\n", "preinst": "#!/bin/sh\necho hello\n", "postinst": "#!/bin/sh\necho hello\n", "prerm": "#!/bin/sh\necho hello\n", "postrm": "#!/bin/sh\necho hello\n", "triggers": "interest /hello\n", "conffiles": "/etc/hello\n",
    "symbols": "libhello.so.1 hello #MINVER#\n", "shlibs": "libhello 1 hello\n", "assert": "type: snap-declaration\nname: hello\n", "yaml": "hello: 1\n", "seed": "d-i hello string x\n", "curtin": "hello: 1\n", "install": "post_install() {\n  echo hello\n}\n", "pacnew": "hello = 1\n", "pacsave": "hello = 1\n", "pacorig": "hello = 1\n", "hook": "[Trigger]\nOperation = Install ; hello\n", "preset": "ALL_kver=hello\n",
    "vcf": "BEGIN:VCARD\r\nVERSION:3.0\r\nFN:hello\r\nTEL;TYPE=CELL:123\r\nEND:VCARD\r\n", "ics": "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nSUMMARY:hello\r\nDTSTART:20260101T100000Z\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n", "rtf": r"{\rtf1\ansi{\fonttbl\f0 Arial;}\b hello\b0\par}",
    "obj": "v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n", "ps": "%!PS\n/Helvetica findfont 40 scalefont setfont 72 600 moveto (hello) show showpage\n", "eps": "%!PS-Adobe-3.0 EPSF-3.0\n%%BoundingBox: 0 0 100 50\n/Helvetica findfont 30 scalefont setfont 5 10 moveto (hello) show\n",
    "dae": "<COLLADA><library_geometries><geometry id='g'><mesh><source id='s'><float_array id='a' count='9'>0 0 0 1 0 0 0 1 0</float_array></source><vertices id='v'><input semantic='POSITION' source='#s'/></vertices><triangles count='1'><input semantic='VERTEX' source='#v' offset='0'/><p>0 1 2</p></triangles></mesh></geometry></library_geometries></COLLADA>",
    "run": "#!/bin/sh\necho hello\nexit 0\n", "strings": "\"hello\" = \"x\";\n",
}
for e, t in TEXT.items(): put(f"sample.{e}", t)
for n in range(1, 9): put(f"sample.{n}", f".TH HELLO {n}\n.SH NAME\nhello \\- say hello\n")
for name in ".profile .shrc .cshrc .login .logout .kshrc .exrc .mailrc .forward .netrc .rhosts .zshrc .zprofile .zshenv .zlogin .zlogout .bash_profile .bashrc .bash_logout .bash_login .bash_history .zsh_history .inputrc .vimrc .nanorc .xinitrc .xsession .Xresources .dmrc .pam_environment .selected_editor .CFUserTextEncoding .SRCINFO PKGBUILD".split(): put(name, "# hello\nexport HELLO=1\n")
for name in (".hushlogin", ".localized", ".sudo_as_admin_successful"): put(name, b"")
for name in ".ssh .gnupg .Trash .Trashes .Spotlight-V100 .fseventsd .DocumentRevisions-V100 .TemporaryItems .vol .config .local .cache .pki .AppleDouble sample.app sample.framework sample.bundle sample.plugin sample.kext sample.dext sample.xpc sample.prefPane sample.qlgenerator sample.mdimporter sample.saver sample.workflow sample.action sample.scptd sample.rtfd sample.sparsebundle".split():
    os.makedirs(path(name), exist_ok=True); put(name + "/hello.txt", "hello\n")

# ---- archives and disk images ----
work = path(".work"); os.makedirs(work, exist_ok=True)
hello = os.path.join(work, "hello.txt"); open(hello, "w").write("hello from inside\n" * 50)
for e in ("zip", "jar", "appx", "msix", "appxbundle", "msixbundle"):
    with zipfile.ZipFile(path(f"sample.{e}"), "w", zipfile.ZIP_DEFLATED) as z: z.write(hello, "hello.txt")
def tar(name, mode):
    with tarfile.open(path(name), mode) as t: t.add(hello, "hello.txt")
for name, mode in {"sample.tar": "w", "sample.tar.gz": "w:gz", "sample.tgz": "w:gz", "sample.tar.bz2": "w:bz2", "sample.tar.xz": "w:xz", "sample.pkg.tar.xz": "w:xz", "sample.pkg.tar.gz": "w:gz", "sample.db": "w:gz", "sample.files": "w:gz"}.items(): tar(name, mode)
for name in ("sample.tar.zst", "sample.pkg.tar.zst"): sh("zstd", "-qf", path("sample.tar"), "-o", path(name))
data = open(hello, "rb").read()
put("sample.gz", gzip.compress(data)); put("sample.xz", lzma.compress(data)); put("sample.bz2", __import__("bz2").compress(data))
# compress(1) writes numbers of 9 bits; as long as the text is short each may simply be one letter.
bits = sum(c << 9 * i for i, c in enumerate(b"hello\n" * 20)); put("sample.Z", b"\x1f\x9d\x90" + bits.to_bytes(135, "little"))
def seven(*a): sh("chroot", R, "/usr/bin/7z", *a)
shared = R + "/tmp/samples"; shutil.rmtree(shared, ignore_errors=True); os.makedirs(shared); shutil.copy(hello, shared)
for e in ("7z", "wim"): seven("a", "-y", f"/tmp/samples/sample.{e}", "/tmp/samples/hello.txt"); shutil.copy(f"{shared}/sample.{e}", path(f"sample.{e}"))
shutil.copy(path("sample.wim"), path("sample.esd"))
inroot("sh", "-c", "cd /tmp/samples; bsdtar -cf sample.xar --format xar hello.txt; bsdtar -cf sample.cpio --format newc hello.txt")
shutil.copy(f"{shared}/sample.cpio", path("sample.cpio")); put("sample.cpgz", gzip.compress(open(path("sample.cpio"), "rb").read()))
shutil.copy(f"{shared}/sample.xar", path("sample.xar")); shutil.copy(path("sample.xar"), path("sample.pkg")); shutil.copy(path("sample.xar"), path("sample.mpkg"))
isodir = os.path.join(work, "disc"); os.makedirs(isodir, exist_ok=True); shutil.copy(hello, isodir)
sh("xorriso", "-as", "mkisofs", "-quiet", "-J", "-r", "-o", path("sample.iso"), isodir)
sh("truncate", "-s", "4M", path("sample.img")); sh("mkfs.vfat", path("sample.img")); sh("mcopy", "-i", path("sample.img"), hello, "::/")
sh("qemu-img", "convert", "-O", "vpc", path("sample.img"), path("sample.vhd")); sh("qemu-img", "convert", "-O", "vhdx", path("sample.img"), path("sample.vhdx"))
sh("mksquashfs", isodir, path("sample.snap"), "-noappend", "-quiet", "-no-progress")

def cab(files):
    """A cabinet with one uncompressed folder."""
    body = b"".join(d for _, d in files); names = b""; at = 0
    for n, d in files: names += struct.pack("<IIHHHH", len(d), at, 0, 0x5C21, 0, 0x20) + n.encode() + b"\0"; at += len(d)
    first = 36 + 8; data = first + len(names)
    return struct.pack("<4sIIIIIBBHHHHH", b"MSCF", 0, data + 8 + len(body), 0, first, 0, 3, 1, 1, len(files), 0, 1, 0) + struct.pack("<IHH", data, 1, 0) + names + struct.pack("<IHH", 0, len(body), len(body)) + body
for e in ("cab", "msu", "themepack"): put(f"sample.{e}", cab([("hello.txt", data)]))

def dmg(raw):
    """Apple disk image: compressed pieces of a disk, their table as a property list, and the trailer."""
    raw += bytes(-len(raw) % 512); sectors = len(raw) // 512; piece = 512; blob = b""; table = b""
    for s in range(0, sectors, piece):
        n = min(piece, sectors - s); z = zlib.compress(raw[s * 512:(s + n) * 512]); table += struct.pack(">IIQQQQ", 0x80000005, 0, s, n, len(blob), len(z)); blob += z
    table += struct.pack(">IIQQQQ", 0xFFFFFFFF, 0, sectors, 0, len(blob), 0)
    mish = struct.pack(">4sIQQQII24x", b"mish", 1, 0, sectors, 0, 0x208, 0) + struct.pack(">II128x", 2, 32) + struct.pack(">I", len(table) // 40) + table
    xml = plist({"resource-fork": {"blkx": [{"Attributes": "0x0050", "Data": mish, "ID": "0", "Name": "whole disk"}]}}, plistlib.FMT_XML)
    koly = struct.pack(">4sIIIQQQQQII16s", b"koly", 4, 512, 1, 0, 0, len(blob), 0, 0, 1, 1, bytes(16)) + struct.pack(">II128x", 2, 32) + struct.pack(">QQ120x", len(blob), len(xml)) + struct.pack(">II128x", 2, 32) + struct.pack(">IQ12x", 1, sectors)
    return blob + xml + koly.ljust(512, b"\0")
image = open(path("sample.img"), "rb").read()
put("sample.dmg", dmg(image))
bands = [image[i:i + 1048576] for i in range(0, len(image), 1048576)]
put("sample.sparseimage", (struct.pack(">4sIIII", b"sprs", 3, 2048, 1, len(image) // 512).ljust(64, b"\0") + b"".join(struct.pack(">I", i + 1) for i in range(len(bands)))).ljust(4096, b"\0") + b"".join(bands))

# ---- packages and programs ----
pk = os.path.join(work, "deb"); os.makedirs(pk + "/DEBIAN", exist_ok=True); os.makedirs(pk + "/usr/share/hello", exist_ok=True); shutil.copy(hello, pk + "/usr/share/hello/")
open(pk + "/DEBIAN/control", "w").write("Package: hello-sample\nVersion: 1\nArchitecture: all\nMaintainer: x <x@example.com>\nDescription: hello\n")
os.chmod(pk + "/DEBIAN", 0o755); sh("dpkg-deb", "--root-owner-group", "-b", pk, path("sample.deb"))
for e in ("udeb", "ddeb"): shutil.copy(path("sample.deb"), path(f"sample.{e}"))
src = os.path.join(work, "h.c"); open(src, "w").write("#include <stdio.h>\nint hello(void) { puts(\"hello\"); return 0; }\nint main(void) { return hello(); }\n")
sh("gcc", "-c", "-o", path("sample.o"), src); sh("gcc", "-shared", "-fPIC", "-o", path("sample.so"), src); sh("gcc", "-o", path("sample.bin"), src); shutil.copy(path("sample.bin"), path("sample")); shutil.copy(path("sample.so"), path("sample.so.1"))
sh("ar", "rcs", path("sample.a"), path("sample.o"))
appimage = bytearray(open(path("sample.bin"), "rb").read()); appimage[8:11] = b"AI\x02"; put("sample.AppImage", bytes(appimage))
put("sample.flatpakref", "[Flatpak Ref]\nName=org.example.hello\nTitle=hello\nBranch=stable\nUrl=https://example.com/\n"); put("sample.flatpak", b"flatpak\0" + bytes(64))
kernel = sorted(f for f in os.listdir(R + "/boot") if f.startswith("vmlinuz-"))[-1]
shutil.copy(f"{R}/boot/{kernel}", path("vmlinuz")); shutil.copy(path("vmlinuz"), path("bzImage"))
modules = f"{R}/usr/lib/modules/{kernel[8:]}/kernel/drivers"
zst = sh("find", modules, "-name", "dummy.ko.zst", "-o", "-name", "uinput.ko.zst", text=True).split()[0]
shutil.copy(zst, path("sample.ko.zst")); sh("zstd", "-dqf", zst, "-o", path("sample.ko")); put("sample.ko.xz", lzma.compress(open(path("sample.ko"), "rb").read())); put("sample.ko.gz", gzip.compress(open(path("sample.ko"), "rb").read()))
def macho():
    """The smallest honest dynamic library for 64-bit Intel Macs: a header and its own name."""
    name = b"/usr/lib/hello.dylib\0".ljust(24, b"\0"); cmd = struct.pack("<IIIIII", 0xD, 24 + len(name), 24, 2, 65536, 65536) + name
    return struct.pack("<IiiIIIII", 0xFEEDFACF, 0x01000007, 3, 6, 1, len(cmd), 0x85, 0) + cmd
put("sample.dylib", macho())
dts = os.path.join(work, "t.dts"); open(dts, "w").write("/dts-v1/;\n/ { model = \"hello board\"; };\n"); shutil.copy(dts, shared + "/t.dts")
inroot("dtc", "-q", "-I", "dts", "-O", "dtb", "-o", "/tmp/samples/t.dtb", "/tmp/samples/t.dts"); shutil.copy(shared + "/t.dtb", path("sample.dtb")); shutil.copy(shared + "/t.dtb", path("sample.dtbo"))

# ---- certificates and keys ----
key, crt = os.path.join(work, "k.pem"), os.path.join(work, "c.pem")
sh("openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-keyout", key, "-out", crt, "-subj", "/CN=hello", "-days", "30")
shutil.copy(crt, path("sample.crt")); sh("openssl", "x509", "-in", crt, "-outform", "DER", "-out", path("sample.cer")); sh("openssl", "crl2pkcs7", "-nocrl", "-certfile", crt, "-outform", "DER", "-out", path("sample.p7b")); shutil.copy(path("sample.p7b"), path("sample.cat"))
sh("openssl", "pkcs12", "-export", "-inkey", key, "-in", crt, "-out", path("sample.pfx"), "-passout", "pass:", "-name", "hello")
prof = os.path.join(work, "p.plist"); open(prof, "wb").write(plist({"Name": "hello", "PayloadType": "Configuration"}, plistlib.FMT_XML))
sh("openssl", "smime", "-sign", "-nodetach", "-binary", "-in", prof, "-signer", crt, "-inkey", key, "-outform", "DER", "-out", path("sample.provisionprofile")); put("sample.mobileconfig", open(prof, "rb").read())
gh = os.path.join(work, "gpg"); os.makedirs(gh, mode=0o700, exist_ok=True); g = ["gpg", "--homedir", gh, "--batch", "--yes", "--passphrase", ""]
sh(*g, "--quick-gen-key", "hello@example.com", "rsa2048", "default", "never"); put("sample.gpg", sh(*g, "--export")); put("sample.asc", sh(*g, "--armor", "--export")); sh(*g, "-o", path("sample.sig"), "--detach-sign", hello)
subprocess.run(["gpgconf", "--homedir", gh, "--kill", "all"])

# ---- Windows ----
def lnk(target):
    info = struct.pack("<IIIIIII", 0, 28, 1, 28, 45, 0, 0); vol = struct.pack("<IIII", 17, 3, 0, 16) + b"\0"; base = target.encode() + b"\0"
    info = bytearray(info + vol + base + b"\0"); struct.pack_into("<I", info, 0, len(info)); struct.pack_into("<I", info, 24, len(info) - 1)
    return (b"L\0\0\0" + bytes.fromhex("0114020000000000c000000000000046") + struct.pack("<I", 0x82)).ljust(0x4C, b"\0") + bytes(info)
put("sample.lnk", lnk("C:\\hello\\hello.exe"))
put("sample.pif", (b"\0\0" + b"hello".ljust(30) + struct.pack("<HH", 640, 0) + b"HELLO.EXE".ljust(63, b"\0")).ljust(369, b"\0"))
def oldlog():
    names = "hello\0PC\0".encode("utf-16-le"); text = "hello happened\0".encode("utf-16-le"); body = 56 + len(names); size = body + len(text); size += -size % 4 + 4
    rec = (struct.pack("<I4sIIIIHHHHIIIIII", size, b"LfLe", 1, 1700000000, 1700000000, 7, 4, 1, 0, 0, 0, body, 0, 0, 0, 0) + names + text).ljust(size - 4, b"\0") + struct.pack("<I", size)
    return struct.pack("<I4s10I", 48, b"LfLe", 1, 1, 48, 48 + size, 2, 1, 65536, 0, 0, 48) + rec
put("sample.evt", oldlog())
put("sample.nls", struct.pack("<13H", 13, 1252, 1, 63, 0xFFFD, 63, 63, *[0] * 6) + struct.pack("<H", 0) + b"".join(struct.pack("<H", ord(bytes([b]).decode("cp1252", "replace"))) for b in range(256)))
def minidump():
    name = "C:\\hello.dll".encode("utf-16-le"); mods = struct.pack("<I", 1) + struct.pack("<QIIII", 0x400000, 4096, 0, 0, 32 + 24 + 56 + 112).ljust(108, b"\0"); sysinfo = struct.pack("<HHHBBIIII", 9, 6, 1, 4, 1, 10, 0, 22631, 2).ljust(56, b"\0")
    return struct.pack("<4sIIIIIQ", b"MDMP", 0xA793, 2, 32, 0, 1700000000, 0) + struct.pack("<IIIIII", 7, 56, 56, 4, 112, 112) + sysinfo + mods + struct.pack("<I", len(name)) + name + b"\0\0"
put("sample.dmp", minidump())
put("sample.etl", bytes(64) + "hello trace session".encode("utf-16-le") + bytes(64)); put("sample.tmp", b"\x01\x02\0\0hello temporary\0"); put("sample.dat", b"\x01\x02\0\0hello data\0\0")

# ---- macOS ----
info = {"CFBundleName": "hello", "List": [1, 2]}
put("sample.plist", plist(info)); put("sample.receipt", plist(info)); put("sample.shortcut", plist({"WFWorkflowActions": [{"WFWorkflowActionIdentifier": "hello"}]}))
put("sample.webarchive", plist({"WebMainResource": {"WebResourceData": b"<html><body><p>hello</p></body></html>", "WebResourceURL": "https://example.com/", "WebResourceMIMEType": "text/html"}}))
put(".DS_Store", b"\0\0\0\x01Bud1" + bytes(40) + struct.pack(">I", 5) + "hello".encode("utf-16-be") + b"Ilocblob" + struct.pack(">IIIII", 16, 64, 128, 0xFFFFFFFF, 0xFFFF0000) + bytes(64))
def bom():
    blocks = [b""]
    def add(b): blocks.append(b); return len(blocks) - 1
    entries = []
    for i, (parent, name, kind, size) in enumerate([(0, ".", 2, 0), (1, "hello.txt", 1, 900)], 1):
        i2 = add(struct.pack(">BBHHIIIIBII", kind, 1, 15, 0o100644 if kind == 1 else 0o40755, 0, 0, 1700000000, size, 1, 0, 0)); entries.append((add(struct.pack(">II", i, i2)), add(struct.pack(">I", parent) + name.encode() + b"\0")))
    leaf = add(struct.pack(">HHII", 1, len(entries), 0, 0) + b"".join(struct.pack(">II", *e) for e in entries)); tree = add(b"tree" + struct.pack(">IIIIB", 1, leaf, 4096, len(entries), 0))
    data, table = b"", [(0, 0)]
    for b in blocks[1:]: table.append((512 + len(data), len(b))); data += b
    index = struct.pack(">I", len(table)) + b"".join(struct.pack(">II", *t) for t in table) + struct.pack(">I", 0); v = struct.pack(">IIB", 1, tree, 5) + b"Paths"
    return struct.pack(">8sIIIIII", b"BOMStore", 1, len(blocks) - 1, 512 + len(data), len(index), 512 + len(data) + len(index), len(v)).ljust(512, b"\0") + data + index + v
put("sample.bom", bom())
put(".Xauthority", b"".join(struct.pack(">H", 256) + b"".join(struct.pack(">H", len(p)) + p for p in (b"hello", b"0", b"MIT-MAGIC-COOKIE-1", bytes(16))) for _ in range(1)))
sock = __import__("socket").socket(__import__("socket").AF_UNIX); os.path.exists(path("sample.sock")) and os.remove(path("sample.sock")); sock.bind(path("sample.sock"))
put("sample.scpt", b"FasdUAS 1.101.10\x0e\0\0\0\x04\x0f\xff\xfe\0hello script\0\xfa\xde\xde\xad"); put("sample.keychain", b"kych\0\x01\0\0" + bytes(16) + b"hello keychain\0"); put("sample.keychain-db", b"kych\0\x01\0\0" + bytes(16) + b"hello keychain\0")
put("sample.asl", b"ASL DB\0\0\0\0\0\x02" + bytes(60) + b"hello log\0"); put("sample.tracev3", b"\0\x10\0\0\x11\0\0\0" + bytes(60) + b"hello trace\0"); put("._sample", b"\0\x05\x16\x07\0\x02\0\0" + b"Mac OS X        " + bytes(20) + b"hello fork\0")
journal = inroot("sh", "-c", "cd /tmp/samples; printf '__REALTIME_TIMESTAMP=1700000000000000\\nMESSAGE=hello journal\\n_BOOT_ID=0123456789abcdef0123456789abcdef\\n\\n' | /usr/lib/systemd/systemd-journal-remote -o s.journal - 2>&1; ls -la s.journal >&2; true") if os.path.exists(R + "/usr/lib/systemd/systemd-journal-remote") else None
if journal is not None: shutil.copy(shared + "/s.journal", path("sample.journal"))

# ---- pictures ----
def heic():
    """An iPhone photo in small: one HEVC picture (from x265) in the container that Apple uses."""
    inroot("runuser", "-u", "sampler", "--", "env", "HOME=/tmp/samples", "timeout", "50", "cvlc", "-I", "dummy", "/tmp/samples/v.webm", "--sout=#transcode{vcodec=hevc,vb=400}:std{access=file,mux=mp4,dst=/tmp/samples/h.mp4}", "vlc://quit")
    movie = open(shared + "/h.mp4", "rb").read(); at = movie.index(b"hvcC") - 4; hvcc = movie[at:at + struct.unpack_from(">I", movie, at)[0]]
    # The first key picture among the pieces of the film.
    at = movie.index(b"mdat") + 4
    while True:
        n = struct.unpack_from(">I", movie, at)[0]; picture = movie[at + 4:at + 4 + n]; at += 4 + n
        if 16 <= picture[0] >> 1 & 63 <= 21: break
    box = lambda t, *b: struct.pack(">I", 8 + sum(map(len, b))) + t + b"".join(b); full = lambda t, v, *b: box(t, struct.pack(">I", v), *b)
    body = struct.pack(">I", len(picture)) + picture; ftyp = box(b"ftyp", b"heic\0\0\0\0mif1heic")
    def meta(at): return full(b"meta", 0, full(b"hdlr", 0, bytes(4), b"pict", bytes(13)), full(b"pitm", 0, b"\0\1"), full(b"iloc", 0, b"\x44\0\0\1", struct.pack(">HHHII", 1, 0, 1, at, len(body))),
        full(b"iinf", 0, b"\0\1", full(b"infe", 0x02000000, b"\0\1\0\0hvc1\0")), box(b"iprp", box(b"ipco", hvcc, full(b"ispe", 0, struct.pack(">II", 160, 120))), full(b"ipma", 0, struct.pack(">IHB", 1, 1, 2), b"\x81\x02")))
    return ftyp + meta(len(ftyp) + len(meta(0)) + 8) + box(b"mdat", body)
ppm = b"P6\n32 32\n255\n" + b"".join(bytes([x * 8, y * 8, 128]) for y in range(32) for x in range(32)); put(".work/p.ppm", ppm); shutil.copy(path(".work/p.ppm"), shared)
for e in ("bmp", "jpg", "png", "gif", "tif", "webp"): sh("convert", path(".work/p.ppm"), path(f"sample.{e}"))
shutil.copy(path("sample.png"), shared + "/p.png")
shutil.copy(path("sample.jpg"), path("sample.jpeg")); shutil.copy(path("sample.tif"), path("sample.tiff"))
png = open(path("sample.png"), "rb").read()
ico = lambda kind: struct.pack("<HHH", 0, kind, 1) + struct.pack("<BBBBHHII", 32, 32, 0, 0, 1, 32, len(png), 22) + png
put("sample.ico", ico(1)); put("sample.cur", ico(2)); frame = ico(1)
chunk = lambda i, b: i + struct.pack("<I", len(b)) + b + bytes(len(b) % 2)
ani = b"ACON" + chunk(b"anih", struct.pack("<9I", 36, 1, 1, 0, 0, 0, 0, 10, 1)) + chunk(b"LIST", b"fram" + chunk(b"icon", frame)); put("sample.ani", b"RIFF" + struct.pack("<I", len(ani)) + ani)
inroot("png2icns", "/tmp/samples/p.icns", "/tmp/samples/p.png"); shutil.copy(shared + "/p.icns", path("sample.icns"))
sh("convert", path(".work/p.ppm"), path("sample.psd"))
def dng():
    """A tiny camera photo: 64 x 48 sensor values behind a red-green-green-blue filter."""
    w, h = 64, 48; pixels = b"".join(struct.pack("<H", 400 + 50 * x + 30 * y) for y in range(h) for x in range(w)); tags = []; extra = b""
    def tag(n, kind, *v):
        nonlocal extra
        fmt = {1: "B", 2: "s", 3: "H", 4: "I", 5: "II", 10: "ii"}[kind]; b = v[0] if kind == 2 else b"".join(struct.pack("<" + fmt, *(x if isinstance(x, tuple) else (x,))) for x in v); tags.append((n, kind, len(b) if kind == 2 else len(v), b))
    tag(254, 4, 0); tag(256, 4, w); tag(257, 4, h); tag(258, 3, 16); tag(259, 3, 1); tag(262, 3, 32803); tag(271, 2, b"Hello\0"); tag(272, 2, b"Camera\0"); tag(273, 4, 8); tag(277, 3, 1); tag(278, 4, h); tag(279, 4, len(pixels)); tag(284, 3, 1); tag(33421, 3, 2, 2); tag(33422, 1, 0, 1, 1, 2)
    tag(50706, 1, 1, 4, 0, 0); tag(50708, 2, b"Hello Camera\0"); tag(50717, 4, 6000); tag(50721, 10, *[(int(i % 4 == 0), 1) for i in range(9)]); tag(50728, 5, (1, 1), (1, 1), (1, 1)); tag(50778, 3, 21)
    start = 8 + len(pixels); at = start + 2 + 12 * len(tags) + 4; ifd = struct.pack("<H", len(tags))
    for n, k, c, b in tags:
        if len(b) <= 4: ifd += struct.pack("<HHI", n, k, c) + b.ljust(4, b"\0")
        else: ifd += struct.pack("<HHII", n, k, c, at + len(extra)); extra += b + bytes(len(b) % 2)
    return b"II*\0" + struct.pack("<I", start) + pixels + ifd + struct.pack("<I", 0) + extra
put("sample.dng", dng()); put("sample.raw", dng())
inroot("gs", "-q", "-dBATCH", "-dNOPAUSE", "-sDEVICE=pdfwrite", "-sOutputFile=/tmp/samples/p.pdf", "-c", "/Helvetica findfont 40 scalefont setfont 72 600 moveto (hello) show showpage"); shutil.copy(shared + "/p.pdf", path("sample.pdf"))
usda = "#usda 1.0\ndef Mesh \"hello\" {\n int[] faceVertexCounts = [3]\n int[] faceVertexIndices = [0, 1, 2]\n point3f[] points = [(0,0,0), (1,0,0), (0,1,0)]\n}\n"
def usdz():
    """An uncompressed zip whose files start at multiples of 64."""
    b = io.BytesIO()
    with zipfile.ZipFile(b, "w") as z: i = zipfile.ZipInfo("hello.usda"); i.extra = struct.pack("<HH", 0x1986, 64 - (30 + 10 + 4) % 64) + bytes(64 - (30 + 10 + 4) % 64); z.writestr(i, usda)
    return b.getvalue()
put("sample.usdz", usdz())

# ---- fonts ----
fonts = os.path.join(os.environ.get("PROJECT", "/src"), "assets/fonts"); ttf = open(f"{fonts}/WorkSans.ttf", "rb").read(); put("sample.ttf", ttf)
otf = sh("find", R + "/usr/share/fonts", "-name", "*.otf", text=True).split()
if otf: shutil.copy(otf[0], path("sample.otf"))
def ttc(f):
    n = struct.unpack(">H", f[4:6])[0]; shift = 16; h = bytearray(f[:12 + 16 * n])
    for i in range(n): o = 12 + 16 * i + 8; struct.pack_into(">I", h, o, struct.unpack_from(">I", h, o)[0] + shift)
    return b"ttcf" + struct.pack(">HHII", 1, 0, 1, 16) + bytes(h) + f[12 + 16 * n:]
put("sample.ttc", ttc(ttf))
def dfont(f):
    d = struct.pack(">I", len(f)) + f; m = bytes(16) + bytes(8) + struct.pack(">HH", 28, 50) + struct.pack(">H", 0) + struct.pack(">4sHH", b"sfnt", 0, 10) + struct.pack(">HHI4x", 128, 0xFFFF, 0)
    head = struct.pack(">IIII", 256, 256 + len(d), len(d), len(m)); return head.ljust(256, b"\0") + d + head + m[16:]
put("sample.dfont", dfont(ttf))

# ---- sound and video, 1 second each ----
rate = 44100; wav = b"".join(struct.pack("<h", int(9000 * ((i // 50) % 2 * 2 - 1))) for i in range(rate))
put("sample.wav", b"RIFF" + struct.pack("<I", 36 + len(wav)) + b"WAVEfmt " + struct.pack("<IHHIIHH", 16, 1, 1, rate, rate * 2, 2, 16) + b"data" + struct.pack("<I", len(wav)) + wav); shutil.copy(path("sample.wav"), shared + "/s.wav")
put("sample.aiff", b"FORM" + struct.pack(">I", 46 + len(wav)) + b"AIFFCOMM" + struct.pack(">IhIh", 18, 1, rate, 16) + bytes.fromhex("400eac44000000000000") + b"SSND" + struct.pack(">III", len(wav) + 8, 0, 0) + b"".join(wav[i + 1:i + 2] + wav[i:i + 1] for i in range(0, len(wav), 2))); shutil.copy(path("sample.aiff"), path("sample.aif"))
put("sample.caf", b"caff" + struct.pack(">HH", 1, 0) + b"desc" + struct.pack(">qd4sIIIII", 32, float(rate), b"lpcm", 2, 2, 1, 1, 16) + b"data" + struct.pack(">qI", len(wav) + 4, 0) + wav)
put("sample.mid", b"MThd" + struct.pack(">IHHH", 6, 0, 1, 96) + b"MTrk" + struct.pack(">I", 12) + bytes([0, 0x90, 60, 100, 96, 0x80, 60, 0, 0, 0xFF, 0x2F, 0])); shutil.copy(path("sample.mid"), path("sample.midi"))
inroot("useradd", "-M", "sampler") if not any(l.startswith("sampler:") for l in open(R + "/etc/passwd")) else None
os.chmod(shared, 0o777)
def vlc(dst, sout, src="s.wav"):
    inroot("runuser", "-u", "sampler", "--", "env", "HOME=/tmp/samples", "timeout", "50", "cvlc", "-I", "dummy", "--no-metadata-network-access", f"/tmp/samples/{src}", f"--sout=#transcode{{{sout.split('|')[0]}}}:std{{access=file,mux={sout.split('|')[1]},dst=/tmp/samples/{dst}}}", "vlc://quit"); shutil.copy(f"{shared}/{dst}", path(dst))
try:
    vlc("sample.mp3", "acodec=mp3,ab=128|dummy"); vlc("sample.wma", "acodec=wma2,ab=128|asf"); vlc("sample.m4a", "acodec=mp4a,ab=128|mp4"); vlc("sample.aac", "acodec=mp4a,ab=128|avformat{mux=adts}")
    for e in ("m4p", "m4r"): shutil.copy(path("sample.m4a"), path(f"sample.{e}"))
    inroot("sh", "-c", "HOME=/tmp gst-launch-1.0 -q videotestsrc num-buffers=25 ! video/x-raw,width=160,height=120,framerate=25/1 ! vp8enc ! webmmux ! filesink location=/tmp/samples/v.webm; chmod a+r /tmp/samples/v.webm")
    inroot("sh", "-c", "HOME=/tmp gst-launch-1.0 -q videotestsrc num-buffers=25 ! video/x-raw,width=160,height=120,framerate=25/1 ! vp8enc ! matroskamux ! filesink location=/tmp/samples/v.mkv"); shutil.copy(shared + "/v.mkv", path("sample.mkv"))
    vlc("sample.mp4", "vcodec=h264|mp4", "v.webm"); vlc("sample.avi", "vcodec=mp4v|avi", "v.webm"); vlc("sample.wmv", "vcodec=WMV2|asf", "v.webm"); vlc("sample.mov", "vcodec=h264|mov", "v.webm")
    put("sample.heic", heic()); shutil.copy(path("sample.heic"), path("sample.heif"))
    shutil.copy(path("sample.mp4"), path("sample.m4v")); shutil.copy(path("sample.mov"), path("sample.qt"))
finally: inroot("userdel", "sampler")

if real:
    for f in os.listdir(real): shutil.copyfile(os.path.join(real, f), path(f))
if os.path.exists(path("sample.msi")): shutil.copy(path("sample.msi"), path("sample.msp"))
shutil.rmtree(work); shutil.rmtree(shared)
print(len(os.listdir(out)), "samples in", out)
