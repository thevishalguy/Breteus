//! Finds out what a file is, first from its bytes and then from its name, and turns it into something to show.
use crate::{formats::{self, Facts}, model::{self, Model}, text};
use breteus_ui::{encoding, gtk::{self, glib}, run};
use std::{fs, io::Read, path::{Path, PathBuf}, process::{Command, Stdio}};

#[derive(Debug, Default)]
pub enum Body {
    #[default] Nothing,
    Text(String),
    /// Pango markup.
    Rich(String),
    Table(&'static [&'static str], Vec<Vec<String>>),
    /// Path and size of what an archive holds.
    Files(Vec<(String, u64)>),
    Pictures(Vec<PathBuf>),
    Model(Model),
}

#[derive(Debug, Default)]
pub struct View {
    pub facts: Facts, pub body: Body, pub note: String,
    /// The file to hand to `unpack`, when it is not the original one.
    pub archive: Option<PathBuf>,
    /// Plain text that Notepad can edit.
    pub editable: bool,
    /// It needs a password first.
    pub locked: bool,
}

/// Only so much is read into memory.
const MOST: u64 = 64 << 20;
pub const ROWS: usize = 5000;
const PICTURE_PAGES: u32 = 20;

/// Files that hold other files, by name; many begin with bytes that say so too.
const ARCHIVES: [&str; 62] = ["zip", "7z", "rar", "tar", "gz", "tgz", "bz2", "tbz2", "xz", "txz", "zst", "z", "lz4", "lzma", "cab", "wim", "esd", "swm", "msi", "msp", "msu", "msix", "appx", "msixbundle", "appxbundle", "jar", "apk", "aab", "ipa", "iso", "img", "vhd", "vhdx", "vmdk", "vdi", "qcow2", "dmg", "sparseimage", "pkg", "mpkg", "xar",
    "cpio", "cpgz", "rpm", "deb", "udeb", "ddeb", "snap", "squashfs", "themepack", "deskthemepack", "a", "lib", "ar", "chm", "db", "files", "crx", "whl", "docx", "xlsx", "pptx"];
const PHOTOS: [&str; 12] = ["raw", "dng", "cr2", "crw", "nef", "arw", "orf", "rw2", "raf", "pef", "srw", "mrw"];
const CERTIFICATES: [&str; 12] = ["cer", "crt", "pem", "der", "p7b", "p7c", "p7s", "p7m", "cat", "pfx", "p12", "provisionprofile"];

fn command(work: &Path, argv: &[&str]) -> Result<Vec<u8>, String> {
    // A damaged file must not keep a tool busy for ever.
    let out = Command::new("timeout").arg("60").args(argv).current_dir(work).stdin(Stdio::null()).env("LC_ALL", "C.UTF-8").output().map_err(|e| format!("{}: {e}", argv[0]))?;
    if out.status.success() { Ok(out.stdout) } else { let e = String::from_utf8_lossy(&out.stderr).trim().to_string(); Err(if e.is_empty() { format!("{} could not read it", argv[0]) } else { e }) }
}
fn lines(work: &Path, argv: &[&str]) -> Result<String, String> { command(work, argv).map(|o| String::from_utf8_lossy(&o).into_owned()) }

pub fn ending(path: &Path) -> String { path.extension().unwrap_or_default().to_string_lossy().to_lowercase() }

fn load(path: &Path) -> Result<Vec<u8>, String> {
    let mut data = Vec::new();
    fs::File::open(path).and_then(|f| f.take(MOST).read_to_end(&mut data)).map_err(|e| e.to_string())?;
    Ok(data)
}

/// `work` is an empty folder for files made on the way. `password` is for certificates that ask for one.
pub fn read(path: &Path, work: &Path, password: &str) -> Result<View, String> {
    let meta = fs::metadata(path).map_err(|e| e.to_string())?;
    if !meta.is_file() {
        use std::os::unix::fs::FileTypeExt;
        let kind = meta.file_type();
        let note = if kind.is_socket() { "This is a socket: programs talk to each other through it. It has no contents of its own." } else if kind.is_fifo() { "This is a pipe between programs. It has no contents of its own." } else if kind.is_dir() { "This is a folder." } else { "This stands for a device, not for a file." };
        return Ok(View { note: note.into(), ..View::default() });
    }
    if meta.len() == 0 { return Ok(View { note: "This file is empty. Some files only mark something by being there.".into(), editable: true, ..View::default() }); }
    let (end, data, file) = (ending(path), load(path)?, path.to_string_lossy().into_owned());
    let known = known(path, &file, &end, &data, work, password).unwrap_or_else(|e| Some(View { note: e, ..View::default() }));
    let mut view = match known {
        Some(v) => v,
        None if ARCHIVES.contains(&end.as_str()) || packed(&data) => match contents(path, work) { Ok(v) => android(v, path, &end, work), Err(e) => plain(&data).unwrap_or(View { note: e, ..View::default() }) },
        None => match plain(&data) { Some(v) => v, None if gtk::gdk_pixbuf::Pixbuf::file_info(path).is_some() => View { body: Body::Pictures(vec![path.into()]), ..View::default() }, None => contents(path, work).unwrap_or(View { note: "Breteus does not know this format. This is the readable text inside it.".into(), ..View::default() }) },
    };
    if matches!(view.body, Body::Nothing) && !view.locked {
        let found = text::strings(&data, ROWS);
        if !found.is_empty() { view.body = Body::Text(found.join("\n")); }
    }
    if let Ok(kind) = run(&["file", "-b", "--", &file]) { view.facts.insert(0, ("Format".into(), kind.trim().chars().take(300).collect())); }
    Ok(view)
}

fn plain(data: &[u8]) -> Option<View> {
    let (text, kind) = encoding::decode(data)?;
    Some(View { facts: vec![("Text".into(), kind.name().into())], body: Body::Text(text), editable: true, ..View::default() })
}

fn packed(d: &[u8]) -> bool {
    [&b"PK\x03\x04"[..], b"7z\xbc\xaf", b"Rar!", b"\x1f\x8b", b"BZh", b"\xfd7zXZ", b"\x28\xb5\x2f\xfd", b"\x1f\x9d", b"MSCF", b"MSWIM", b"xar!", b"!<arch>", b"\xed\xab\xee\xdb", b"hsqs", b"vhdxfile", b"\xd0\xcf\x11\xe0", b"conectix", b"0707"].iter().any(|m| d.starts_with(m)) || d.get(257..262) == Some(b"ustar")
}

/// Say what an Android app is called and what it may do, beside the list of its files.
fn android(mut v: View, path: &Path, end: &str, work: &Path) -> View {
    if !["apk", "aab"].contains(&end) { return v; }
    match breteus_apk::about(path, work) {
        Ok(a) => {
            let processors = if a.processors.is_empty() { "all processors".into() } else { a.processors.join(", ") };
            let permissions = if a.permissions.is_empty() { "nothing special".into() } else { a.permissions.iter().map(|p| p.to_lowercase().replace('_', " ")).collect::<Vec<_>>().join(", ") };
            v.facts.splice(0..0, [("App", a.label.clone()), ("Version", a.version.clone()), ("Package", a.package.clone()), ("Needs", format!("{} or later", a.android())), ("Runs on", processors), ("May use", permissions)].map(|(k, t)| (k.to_string(), t)));
            v.note = "An Android app. Open it with Android to install and run it.".into();
        }
        Err(e) => v.note = e,
    }
    v
}

fn table(columns: &'static [&'static str], rows: Vec<Vec<String>>) -> Body { Body::Table(columns, rows) }

/// `None` if neither the bytes nor the name belong to a format with a reader of its own.
fn known(path: &Path, file: &str, end: &str, d: &[u8], work: &Path, password: &str) -> Result<Option<View>, String> {
    let starts = |m: &[u8]| d.starts_with(m);
    let view = |facts: Facts, body: Body| Ok(Some(View { facts, body, ..View::default() }));
    let damaged = |what: &str| format!("{what} is damaged or of an unknown version. This is the readable text inside it.");
    let clear = || encoding::decode(d).map(|t| t.0);

    // ---- Windows ----
    if starts(b"regf") {
        let out = lines(work, &["reglookup", "-H", file])?;
        let rows = out.lines().take(ROWS).map(|l| { let mut p = l.splitn(4, ','); let mut next = || decode_percent(p.next().unwrap_or_default()); vec![next(), next().to_lowercase(), next()] }).collect();
        return view(vec![("Kind".into(), "Part of the Windows registry".into())], table(&["Key", "Type", "Value"], rows));
    }
    if starts(b"ElfFile\0") {
        let mut log = evtx::EvtxParser::from_path(path).map_err(|e| e.to_string())?;
        let rows: Vec<_> = log.records_json_value().filter_map(Result::ok).take(ROWS).map(|r| event(&r.data)).collect();
        return view(vec![("Events".into(), rows.len().to_string())], table(&["Time", "Source", "Event", "Level", "Details"], rows));
    }
    if d.get(4..8) == Some(b"LfLe") { let rows = formats::old_events(d, ROWS); return view(vec![("Events".into(), rows.len().to_string())], table(&["Time", "Source", "Event", "Level", "Details"], rows)); }
    if starts(b"L\0\0\0\x01\x14\x02\0") { return view(formats::shortcut(d).ok_or_else(|| damaged("The shortcut"))?, Body::Nothing); }
    if starts(b"MDMP") || starts(b"PAGEDU64") { let (facts, modules) = formats::dump(d).ok_or_else(|| damaged("The crash dump"))?; return view(facts, if modules.is_empty() { Body::Nothing } else { table(&["Loaded module", "Size", "Address"], modules) }); }
    if starts(b"MZ") { return Ok(Some(program(path, d, work))); }
    if end == "pif" { return view(formats::pif(d).ok_or_else(|| damaged("The file"))?, Body::Nothing); }
    if end == "nls" && let Some((facts, text)) = formats::code_page(d) { return view(facts, if text.is_empty() { Body::Nothing } else { Body::Text(text) }); }
    if end == "etl" { return Ok(Some(View { note: "A trace that Windows recorded about itself. Only Windows' own tools can name its events; this is the readable text inside it.".into(), ..View::default() })); }

    // ---- Linux and Unix ----
    let inner = Path::new(path.file_stem().unwrap_or_default()).extension().unwrap_or_default().to_string_lossy().to_lowercase();
    if end == "ko" || inner == "ko" {
        // Ubuntu's modinfo reads drivers packed with xz and zstd, but not with gzip.
        let plain = work.join("driver.ko");
        let from = if end == "gz" { fs::write(&plain, command(work, &["gzip", "-dc", file])?).map_err(|e| e.to_string())?; plain.to_string_lossy().into_owned() } else { file.to_string() };
        let info = lines(work, &["modinfo", &from])?;
        return view(vec![("Kind".into(), "Driver or other part of the Linux kernel".into())], table(&["About", ""], info.lines().filter_map(|l| l.split_once(':')).map(|(k, v)| vec![k.trim().into(), v.trim().into()]).collect()));
    }
    if starts(b"\x7fELF") || [0xfeed_face_u32, 0xfeed_facf, 0xcafe_babe].iter().any(|m| starts(&m.to_be_bytes()) || starts(&m.to_le_bytes())) { return Ok(Some(program(path, d, work))); }
    if starts(b"!<arch>\n") && end == "a" { let mut v = contents(path, work)?; v.facts.push(("Kind".into(), "Library for building programs".into())); return Ok(Some(v)); }
    if starts(b"LPKSHHRH") { return view(Facts::new(), Body::Text(lines(work, &["journalctl", "--no-pager", "-o", "short-iso", "-n", "5000", "--file", file])?)); }
    if starts(b"\xd0\x0d\xfe\xed") { return view(vec![("Kind".into(), "Description of a computer's hardware for the Linux kernel".into())], Body::Text(lines(work, &["dtc", "-q", "-I", "dtb", "-O", "dts", file])?)); }
    let section = |e: &str| e.len() == 1 && (b'1'..=b'9').contains(&e.as_bytes()[0]);
    if section(end) || section(&inner) && ["gz", "xz", "zst", "bz2"].contains(&end) {
        let manual = !section(end) || clear().is_some_and(|t| t.lines().any(|l| [".TH", ".Dd", ".SH", ".Sh", ".so"].iter().any(|m| l.starts_with(m))));
        if manual { return view(vec![("Kind".into(), "Manual page".into())], Body::Text(text::unformat(&lines(work, &["env", "MANWIDTH=100", "MAN_KEEP_FORMATTING=", "man", "-P", "cat", "-l", file])?))); }
    }
    if ["gpg", "asc", "sig", "kbx"].contains(&end) {
        let home = work.to_string_lossy();
        let gpg = |a: &[&str]| lines(work, &[&["gpg", "--homedir", &home, "--batch", "--no-tty"], a, &[file]].concat());
        if let Ok(keys) = gpg(&["--show-keys", "--with-fingerprint"]) && !keys.trim().is_empty() { return view(vec![("Kind".into(), "OpenPGP keys".into())], Body::Text(keys)); }
        if let Ok(parts) = gpg(&["--list-packets"]) { return view(vec![("Kind".into(), "OpenPGP signature or message".into())], Body::Text(parts)); }
    }

    if path.file_name().is_some_and(|n| n == ".Xauthority") { return view(vec![("Kind".into(), "Permissions to draw on X11 screens. The keys are not shown.".into())], table(&["Computer", "Screen", "Method"], formats::xauthority(d).ok_or_else(|| damaged("The file"))?)); }

    // ---- macOS ----
    if starts(b"bplist00") || ["plist", "webarchive", "webloc", "mobileconfig", "shortcut", "strings", "provisionprofile", "receipt"].contains(&end) {
        if starts(b"AEA1") { return Ok(Some(View { note: "A shortcut that Apple has signed and packed. Only the Shortcuts app can unpack it.".into(), ..View::default() })); }
        // Signed profiles carry the list in the middle.
        let find = |m: &[u8]| d.windows(m.len()).position(|w| w == m);
        let list = match (find(b"<?xml"), find(b"</plist>")) { (Some(a), Some(b)) if a < b => &d[a..b + 8], _ => d };
        if let Ok(value) = plist::from_bytes::<plist::Value>(list) {
            if let Some(page) = value.as_dictionary().and_then(|v| v.get("WebMainResource")).and_then(|v| v.as_dictionary()) {
                let html = page.get("WebResourceData").and_then(plist::Value::as_data).unwrap_or_default();
                let from = page.get("WebResourceURL").and_then(plist::Value::as_string).unwrap_or_default();
                return view(vec![("Saved from".into(), from.into())], Body::Text(web_text(&String::from_utf8_lossy(html))));
            }
            let mut out = String::new();
            outline(&value, 0, &mut out);
            return view(vec![("Kind".into(), "Property list".into())], Body::Text(out.trim_start().into()));
        }
    }
    if starts(b"\0\0\0\x01Bud1") { return view(vec![("Kind".into(), "What the Mac's Finder remembers about a folder".into())], table(&["Item", "What", "Value"], formats::ds_store(d))); }
    if starts(b"BOMStore") { return view(vec![("Kind".into(), "List of files that a Mac package installed".into())], table(&["File", "Size", "Owner", "Rights"], formats::bill(d).ok_or_else(|| damaged("The list"))?)); }
    if starts(b"FasdUAS") { return Ok(Some(View { note: "A compiled AppleScript. Its steps are stored as codes for macOS; this is the readable text inside it.".into(), ..View::default() })); }
    if starts(b"\0\x05\x16\x07") { return Ok(Some(View { note: "What a Mac noted about the file of the same name without “._”: colours, tags, where it came from. The file itself is not in here.".into(), ..View::default() })); }
    if starts(b"kych") { return Ok(Some(View { note: "A macOS keychain. Its passwords are encrypted and open only on a Mac, with the owner's password. These are the names inside it.".into(), ..View::default() })); }
    if ["tracev3", "asl"].contains(&end) { return Ok(Some(View { note: "A log in macOS' own compressed form. This is the readable text inside it.".into(), ..View::default() })); }
    if starts(b"sprs") {
        let disk = work.join("disk.img");
        formats::sparse_image(d, &mut fs::File::create(&disk).map_err(|e| e.to_string())?)?;
        return contents(&disk, work).map(Some);
    }

    // ---- Pictures and pages ----
    let pictures = |found: Vec<PathBuf>, facts: Facts| if found.is_empty() { Err("There is no picture in this file that Breteus can show.".to_string()) } else { view(facts, Body::Pictures(found)) };
    let png = work.join("picture.png");
    if starts(b"icns") { lines(work, &["icns2png", "-x", "-o", &work.to_string_lossy(), file])?; return pictures(images(work), Facts::new()); }
    if starts(b"RIFF") && d.get(8..12) == Some(b"ACON") {
        for (i, f) in formats::cursor_frames(d).iter().enumerate().take(64) { fs::write(work.join(format!("frame-{i:03}.ico")), f).map_err(|e| e.to_string())?; }
        let frames = images(work);
        return pictures(frames, vec![("Kind".into(), "Animated mouse pointer".into())]);
    }
    if PHOTOS.contains(&end) || starts(b"8BPS") {
        if starts(b"8BPS") {
            // The reader gives up on damaged files with a panic; it runs on a thread, so that only ends this attempt.
            let whole = d.to_vec();
            let (w, h, pixels) = std::thread::spawn(move || psd::Psd::from_bytes(&whole).map(|p| (p.width(), p.height(), p.rgba())).map_err(|e| e.to_string())).join().map_err(|_| damaged("The picture"))??;
            save(&png, w as i32, h as i32, true, &pixels)?;
        } else {
            // Half size takes a quarter of the time and still fills a screen.
            let ppm = command(work, &["dcraw", "-c", "-w", "-h", file])?;
            let mut parts = ppm.splitn(4, |b| *b == b'\n');
            let size = parts.nth(1).and_then(|s| std::str::from_utf8(s).ok()?.split_once(' ')).and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))).ok_or_else(|| damaged("The photo"))?;
            save(&png, size.0, size.1, false, parts.nth(1).unwrap_or_default())?;
        }
        return pictures(images(work), Facts::new());
    }
    if starts(b"%!PS") || starts(b"\xc5\xd0\xd3\xc6") || ["ps", "eps"].contains(&end) {
        lines(work, &["gs", "-q", "-dSAFER", "-dBATCH", "-dNOPAUSE", "-dEPSCrop", "-dTextAlphaBits=4", "-dGraphicsAlphaBits=4", "-r96", "-sDEVICE=png16m", &format!("-dLastPage={PICTURE_PAGES}"), "-sOutputFile=page-%03d.png", file])?;
        return pictures(images(work), Facts::new());
    }
    if ["obj", "dae", "usdz", "usdc", "usda", "usd"].contains(&end) && !(end == "obj" && clear().is_none()) {
        let m = model::read(path, end)?;
        return view(vec![("Triangles".into(), m.triangles.len().to_string()), ("Parts".into(), m.parts.to_string())], Body::Model(m));
    }

    // ---- Certificates ----
    if CERTIFICATES.contains(&end) || starts(b"-----BEGIN CERTIFICATE") || starts(b"-----BEGIN PKCS7") {
        if ["pfx", "p12"].contains(&end) {
            for old in [&[][..], &["-legacy"]] {
                if let Ok(t) = lines(work, &[&["openssl", "pkcs12", "-in", file, "-nokeys", "-info", "-passin", &format!("pass:{password}")], old].concat()) {
                    let names: Vec<&str> = t.lines().filter(|l| l.starts_with("subject=") || l.starts_with("issuer=") || l.contains("friendlyName")).map(str::trim).collect();
                    return Ok(Some(View { facts: vec![("Kind".into(), "Certificate with its private key".into())], body: Body::Text(names.join("\n")), note: "The private key stays hidden.".into(), ..View::default() }));
                }
            }
            return Ok(Some(View { facts: vec![("Kind".into(), "Certificate with its private key".into())], note: if password.is_empty() { "It is protected by a password." } else { "The password is wrong." }.into(), locked: true, ..View::default() }));
        }
        for a in [&["openssl", "x509", "-noout", "-text", "-in", file][..], &["openssl", "pkcs7", "-inform", "DER", "-noout", "-text", "-print_certs", "-in", file], &["openssl", "pkcs7", "-inform", "PEM", "-noout", "-text", "-print_certs", "-in", file]] {
            if let Ok(t) = lines(work, a) && !t.trim().is_empty() {
                let mut facts = Facts::new();
                for (title, mark) in [("Issued to", "Subject: "), ("Issued by", "Issuer: "), ("Valid from", "Not Before: "), ("Valid until", "Not After : ")] { if let Some(v) = t.lines().find_map(|l| l.trim().strip_prefix(mark)) { facts.push((title.into(), v.into())); } }
                return view(facts, Body::Text(t));
            }
        }
    }

    // ---- Documents ----
    if starts(b"{\\rtf") { return view(vec![("Kind".into(), "Rich text".into())], Body::Rich(text::rtf(d))); }
    if ["vcf", "ics", "vcard", "ical"].contains(&end) && let Some(t) = clear() { let c = text::cards(&t); if !c.is_empty() { return Ok(Some(View { body: Body::Text(c), editable: true, ..View::default() })); } }
    Ok(None)
}

fn save(path: &Path, w: i32, h: i32, alpha: bool, pixels: &[u8]) -> Result<(), String> {
    use gtk::gdk_pixbuf::{Colorspace, Pixbuf};
    let row = w * if alpha { 4 } else { 3 };
    if w < 1 || h < 1 || pixels.len() < row as usize * h as usize { return Err("The picture is damaged.".into()); }
    Pixbuf::from_bytes(&glib::Bytes::from(pixels), Colorspace::Rgb, alpha, 8, w, h, row).savev(path, "png", &[]).map_err(|e| e.message().to_string())
}

fn images(folder: &Path) -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> = fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| ["png", "ico"].contains(&ending(p).as_str())).collect();
    all.sort();
    all
}

/// reglookup writes unusual characters as %XX.
fn decode_percent(t: &str) -> String { glib::Uri::unescape_string(t, None).map_or_else(|| t.into(), String::from) }

fn event(e: &serde_json::Value) -> Vec<String> {
    let system = &e["Event"]["System"];
    let id = &system["EventID"];
    let id = id.as_u64().or_else(|| id["#text"].as_u64()).map_or(String::new(), |n| n.to_string());
    let level = match system["Level"].as_u64() { Some(1) => "Critical", Some(2) => "Error", Some(3) => "Warning", Some(5) => "Verbose", _ => "Information" };
    let time = system["TimeCreated"]["#attributes"]["SystemTime"].as_str().unwrap_or_default().chars().take(19).collect::<String>().replace('T', " ");
    let mut details = Vec::new();
    values(&e["Event"]["EventData"], &mut details);
    values(&e["Event"]["UserData"], &mut details);
    vec![time, system["Provider"]["#attributes"]["Name"].as_str().unwrap_or_default().into(), id, level.into(), details.join(" · ").chars().take(1000).collect()]
}
fn values(v: &serde_json::Value, out: &mut Vec<String>) {
    match v {
        serde_json::Value::Object(o) => for (k, v) in o.iter().filter(|(k, _)| !k.starts_with('#') || *k == "#text") { if v.is_object() || v.is_array() { values(v, out) } else if !v.is_null() { out.push(if k == "#text" { v.to_string() } else { format!("{k}: {}", v.as_str().map_or_else(|| v.to_string(), String::from)) }); } },
        serde_json::Value::Array(a) => for v in a { values(v, out) },
        serde_json::Value::Null => {}
        v => out.push(v.as_str().map_or_else(|| v.to_string(), String::from)),
    }
}

fn outline(v: &plist::Value, depth: usize, out: &mut String) {
    use plist::Value as V;
    if depth > 100 { return; }
    let pad = "  ".repeat(depth);
    match v {
        V::Dictionary(d) => for (k, v) in d { out.push_str(&format!("\n{pad}{k}:")); outline(v, depth + 1, out); },
        V::Array(a) => for (i, v) in a.iter().enumerate() { out.push_str(&format!("\n{pad}{}.", i + 1)); outline(v, depth + 1, out); },
        V::String(s) => out.push_str(&format!(" {s}")), V::Boolean(b) => out.push_str(if *b { " yes" } else { " no" }), V::Integer(i) => out.push_str(&format!(" {i}")), V::Real(r) => out.push_str(&format!(" {r}")),
        V::Date(d) => out.push_str(&format!(" {}", d.to_xml_format())), V::Data(d) => out.push_str(&format!(" ({} of data)", breteus_ui::bytes(d.len() as u64))),
        _ => {}
    }
}

/// The words of a web page.
fn web_text(html: &str) -> String {
    let mut out = String::new();
    let mut rest = html;
    while let Some(i) = rest.find('<') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let name: String = rest[1..].chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '/').collect::<String>().to_lowercase();
        let end = if ["script", "style", "head"].contains(&name.as_str()) { rest.to_ascii_lowercase().find(&format!("</{name}")).unwrap_or(rest.len() - 1) } else { 0 };
        if ["p", "/p", "br", "div", "/div", "li", "tr", "h1", "h2", "h3", "/h1", "/h2", "/h3"].contains(&name.as_str()) { out.push('\n'); }
        rest = rest[end..].find('>').map_or("", |j| &rest[end + j + 1..]);
    }
    out.push_str(rest);
    let out = [("&nbsp;", " "), ("&lt;", "<"), ("&gt;", ">"), ("&quot;", "\""), ("&#39;", "'"), ("&amp;", "&")].iter().fold(out, |t, (a, b)| t.replace(a, b));
    let mut lines: Vec<&str> = out.lines().map(str::trim).collect();
    lines.dedup_by(|a, b| a.is_empty() && b.is_empty());
    lines.join("\n").trim().into()
}

/// Programs and libraries of Windows, Linux and macOS.
fn program(path: &Path, d: &[u8], work: &Path) -> View {
    let mut v = View::default();
    let mut add = |k: &str, t: String| if !t.is_empty() { v.facts.push((k.into(), t)); };
    let mut uses: Vec<String> = Vec::new();
    let mut offers: Vec<String> = Vec::new();
    match goblin::Object::parse(d) {
        Ok(goblin::Object::PE(pe)) => {
            let machine = pe.header.coff_header.machine;
            add("Made for", match machine { 0x8664 => "Windows, 64-bit".into(), 0x14c => "Windows, 32-bit".into(), 0xaa64 => "Windows on ARM".into(), m => goblin::pe::header::machine_to_str(m).to_string() });
            let system = pe.header.optional_header.map_or(0, |h| h.windows_fields.subsystem);
            add("Kind", match system { 1 => "Driver or system file", 2 => "Program with windows", 3 => "Program for the command line", 10..=13 => "Runs before the system starts (UEFI)", _ => "" }.into());
            uses = pe.libraries.iter().map(|l| l.to_string()).collect();
            offers = pe.exports.iter().filter_map(|e| e.name.map(String::from)).collect();
        }
        Ok(goblin::Object::Elf(elf)) => {
            add("Made for", format!("Linux, {}", goblin::elf::header::machine_to_str(elf.header.e_machine)));
            add("Kind", match elf.header.e_type { 1 => "Compiled part of a program", 2 => "Program", 3 if elf.interpreter.is_some() => "Program", 3 => "Shared library", 4 => "Memory of a crashed program", _ => "" }.into());
            uses = elf.libraries.iter().map(|l| l.to_string()).collect();
            let names = |syms: &goblin::elf::Symtab, table: &goblin::strtab::Strtab| syms.iter().filter(|s| s.st_shndx != 0 && s.st_bind() == 1).filter_map(|s| table.get_at(s.st_name).map(String::from)).filter(|s| !s.is_empty()).collect::<Vec<_>>();
            offers = names(&elf.dynsyms, &elf.dynstrtab);
            if offers.is_empty() { offers = names(&elf.syms, &elf.strtab); }
        }
        Ok(goblin::Object::Mach(mach)) => {
            use goblin::mach::{Mach, SingleArch};
            let mut one = |m: &goblin::mach::MachO| {
                uses = m.libs.iter().skip(1).map(|l| l.to_string()).collect();
                offers = m.exports().map(|e| e.iter().map(|e| e.name.trim_start_matches('_').to_string()).collect()).unwrap_or_default();
                format!("macOS, {}{}", goblin::mach::constants::cputype::get_arch_name_from_types(m.header.cputype(), m.header.cpusubtype()).unwrap_or("unknown"), match m.header.filetype { 2 => ", program", 6 => ", library", 8 => ", plug-in", 11 => ", kernel extension", _ => "" })
            };
            let made = match &mach { Mach::Binary(m) => one(m), Mach::Fat(f) => f.into_iter().filter_map(Result::ok).filter_map(|a| match a { SingleArch::MachO(m) => Some(one(&m)), _ => None }).collect::<Vec<_>>().join("; ") };
            add("Made for", made);
        }
        _ => {}
    }
    // Windows programs carry their name, version and texts in resources, which 7-Zip writes out as text files.
    if d.starts_with(b"MZ") {
        let file = path.to_string_lossy();
        let part = |name: &str| command(work, &["7z", "e", "-tPE", "-so", "-y", "-r", "--", &file, name]).ok().and_then(|o| encoding::decode(&o)).map(|t| t.0).unwrap_or_default();
        v.facts.extend(breteus_ui::windows_facts(path));
        let texts = part("string.txt");
        if !texts.trim().is_empty() && offers.is_empty() && uses.is_empty() { v.body = Body::Text(texts); return v; }
    }
    let rows: Vec<Vec<String>> = uses.into_iter().map(|u| vec!["Needs".into(), u]).chain(offers.into_iter().map(|o| vec!["Offers".into(), o])).take(ROWS).collect();
    if !rows.is_empty() { v.body = table(&["", "Library or function"], rows); }
    v
}

/// List an archive or disk image.
fn contents(path: &Path, work: &Path) -> Result<View, String> {
    let file = path.to_string_lossy();
    let mut found = match command(work, &["7z", "l", "-slt", "-ba", "--", &file]) { Ok(o) => seven(&String::from_utf8_lossy(&o)), Err(_) => Vec::new() };
    // One packed file inside is often a tar, whose contents are what matters. bsdtar also knows a few kinds that 7-Zip does not.
    if (found.len() <= 1 || found.iter().any(|f| f.0.is_empty())) && let Ok(t) = lines(work, &["bsdtar", "-tvf", &file]) {
        let more: Vec<_> = t.lines().filter(|l| !l.starts_with('d')).filter_map(|l| { let f: Vec<&str> = l.split_whitespace().collect(); Some((f.get(8..)?.join(" "), f.get(4)?.parse().ok()?)) }).collect();
        if !more.is_empty() { found = more; }
    }
    if found.is_empty() { return Err("The archive is empty, damaged, or of a kind that Breteus cannot unpack.".into()); }
    let system = match ending(path).as_str() { "rpm" => "Fedora and openSUSE", "ipa" => "iPhones", "dmg" | "pkg" | "mpkg" => "macOS", "msix" | "appx" | "msixbundle" | "appxbundle" | "msu" | "msp" => "Windows", "snap" => "Snap, which Breteus does not use", "zst" if path.to_string_lossy().contains(".pkg.tar") => "Arch Linux", _ => "" };
    let note = if system.is_empty() { String::new() } else { format!("Software for {system}. You can look inside and unpack it, but not install it here: get its .deb, AppImage or Flatpak for that.") };
    let size = found.iter().map(|f| f.1).sum();
    let facts = vec![("Files".into(), found.len().to_string()), ("Unpacked size".into(), breteus_ui::bytes(size))];
    Ok(View { facts, body: Body::Files(found), note, archive: Some(path.into()), ..View::default() })
}

/// `7z l -slt`: blocks of `Name = value`.
fn seven(text: &str) -> Vec<(String, u64)> {
    let mut out = Vec::new();
    for block in text.replace("\r\n", "\n").split("\n\n") {
        let get = |k: &str| block.lines().find_map(|l| l.strip_prefix(k)?.strip_prefix(" = ")).unwrap_or_default();
        if get("Path").is_empty() || get("Folder") == "+" || get("Attributes").starts_with('D') { continue; }
        out.push((get("Path").to_string(), get("Size").parse().unwrap_or(0)));
    }
    out
}

/// Unpack everything, or one file, into an empty folder.
pub fn unpack(archive: &Path, only: Option<&str>, into: &Path) -> Result<(), String> {
    let (file, to) = (archive.to_string_lossy(), into.to_string_lossy());
    let out = format!("-o{to}");
    let mut seven = vec!["7z", "x", "-y", &out, "--", &file];
    if let Some(o) = only { seven.push(o); }
    let empty = || fs::read_dir(into).map_or(true, |mut d| d.next().is_none());
    let first = breteus_ui::run(&seven).map(drop);
    let single = || { let mut d = fs::read_dir(into).into_iter().flatten().flatten().map(|e| e.path()); let one = d.next()?; if d.next().is_none() && one.is_file() { Some(one) } else { None } };
    // 7-Zip takes the outer layer off a packed tar; bsdtar goes on to the files.
    if first.is_err() || empty() || single().is_some_and(|p| ["tar", "cpio"].contains(&ending(&p).as_str()) || p.extension().is_none()) {
        let mut tar = vec!["bsdtar", "--no-same-owner", "-xf", &file, "-C", &to];
        if let Some(o) = only { tar.push(o); }
        let layer = single();
        match breteus_ui::run(&tar) { Ok(_) => { if let Some(l) = layer { let _ = fs::remove_file(l); } return Ok(()); } Err(e) => if empty() { return Err(first.err().unwrap_or(e)); } }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seven_zip_listing() {
        assert_eq!(seven("Path = a\nFolder = +\nSize = 0\n\nPath = a/b.txt\nFolder = -\nSize = 12\n\nPath = c\nSize = \nAttributes = D\n\nPath = d\nSize = 3\n"), [("a/b.txt".to_string(), 12), ("d".into(), 3)]);
    }

    #[test]
    fn property_lists() {
        let v: plist::Value = plist::from_bytes(b"<?xml version=\"1.0\"?><plist version=\"1.0\"><dict><key>Name</key><string>Mail</string><key>On</key><true/><key>List</key><array><integer>4</integer></array></dict></plist>").unwrap();
        let mut out = String::new();
        outline(&v, 0, &mut out);
        assert_eq!(out, "\nName: Mail\nOn: yes\nList:\n  1. 4");
    }

    #[test]
    fn web_pages() {
        assert_eq!(web_text("<html><head><title>x</title></head><body><script>a<b</script><p>Hi &amp; bye</p><p>2</p></body>"), "Hi & bye\n\n2");
        for broken in ["<", "a<script", "<script>x", "<p"] { web_text(broken); }
    }

    #[test]
    fn events() {
        let e = serde_json::json!({"Event": {"System": {"Provider": {"#attributes": {"Name": "Kernel"}}, "EventID": 41, "Level": 1, "TimeCreated": {"#attributes": {"SystemTime": "2026-01-02T03:04:05.6Z"}}}, "EventData": {"Code": 0, "Name": "x"}}});
        assert_eq!(event(&e), ["2026-01-02 03:04:05", "Kernel", "41", "Critical", "Code: 0 · Name: x"]);
    }

    #[test]
    fn reads_plain_and_empty_files() {
        let dir = std::env::temp_dir().join(format!("breteus-viewer-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let put = |name: &str, d: &[u8]| { let f = dir.join(name); fs::write(&f, d).unwrap(); read(&f, &dir, "").unwrap() };
        assert!(put(".localized", b"").note.contains("empty"));
        assert!(matches!(put("a.reg", b"\xff\xfeW\0i\0n\0"), View { body: Body::Text(t), editable: true, .. } if t == "Win"));
        assert!(matches!(put("a.etl", b"\x01\0\0\x02some words\0\0"), View { body: Body::Text(t), editable: false, .. } if t == "some words"));
        fs::remove_dir_all(dir).unwrap();
    }
}
