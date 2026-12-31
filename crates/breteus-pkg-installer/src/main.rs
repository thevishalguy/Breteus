//! Opens downloaded software: installs .deb, AppImage and Flatpak files, runs programs and scripts, runs Windows programs with Wine, and explains the rest.
use breteus_ipc::Request;
use breteus_ui::{gtk, gtk::{gio, glib, prelude::*}, *};
use std::{fs, io::Read, os::unix::fs::PermissionsExt, path::{Path, PathBuf}, process::{Command, Stdio}, rc::Rc};

#[derive(Clone, Debug)]
enum Kind { Deb, AppImage, FlatpakRef, FlatpakBundle }
#[derive(Clone)]
struct Package { kind: Kind, path: PathBuf, name: String, version: String, publisher: String, size: String, about: String, warning: String,
    /// Free space the installation takes, as far as the file tells.
    needs: u64 }
enum Found { Package(Package), Program(PathBuf), Script(PathBuf), Windows(PathBuf, Windows),
    /// Nothing to install or run: libraries, drivers, packages for other systems, disk images.
    Other(PathBuf) }

#[derive(Clone, Copy, Debug, PartialEq)]
enum Windows { Window, Console, Installer }

const LIVE: &str = "/run/live/medium";
const MB: u64 = 1_000_000;

fn main() -> glib::ExitCode {
    let app = application("org.breteus.PackageInstaller", gio::ApplicationFlags::HANDLES_OPEN | gio::ApplicationFlags::NON_UNIQUE);
    app.connect_activate(|_| alert(None, "Nothing to install", "Open a downloaded app from Files or Chrome."));
    app.connect_open(|app, files, _| for f in files {
        let Some(path) = f.path() else { continue };
        let hold = app.hold();
        background(move || inspect(&path), move |r| { match r { Ok(Found::Package(p)) => ask(p), Ok(Found::Program(p)) => ask_program(p), Ok(Found::Script(p)) => ask_script(p), Ok(Found::Windows(p, kind)) => ask_windows(p, kind), Ok(Found::Other(p)) => look_inside(&p), Err(e) => alert(None, "This file cannot be opened", &e) } drop(hold); });
    });
    app.run()
}

fn look_inside(path: &Path) { launch(&["breteus-viewer", &path.to_string_lossy()]); }

/// A shared library is the same kind of ELF file as most programs, but names no loader (a program header of type 3).
fn runs(path: &Path, magic: &[u8]) -> bool {
    match u16::from_le_bytes([magic[16], magic[17]]) {
        2 => true,
        3 => fs::File::open(path).is_ok_and(|f| {
            let mut d = Vec::new();
            if f.take(4096).read_to_end(&mut d).is_err() { return false; }
            let wide = d[4] == 2;
            let number = |at: usize, n: usize| d.get(at..at + n).map_or(0, |b| b.iter().rev().fold(0usize, |v, b| v << 8 | *b as usize));
            let (from, size, count) = if wide { (number(32, 8), number(54, 2), number(56, 2)) } else { (number(28, 4), number(42, 2), number(44, 2)) };
            (0..count).any(|i| number(from + i * size, 4) == 3)
        }),
        _ => false,
    }
}

/// What a file that begins with "MZ" is. None: a driver or firmware program, which nothing here can run.
fn windows_kind(path: &Path) -> Result<Option<Windows>, String> {
    let mut d = Vec::new();
    fs::File::open(path).and_then(|f| f.take(1 << 16).read_to_end(&mut d)).map_err(|e| e.to_string())?;
    let number = |at: usize, n: usize| d.get(at..at + n).map_or(0, |b| b.iter().rev().fold(0usize, |v, b| v << 8 | *b as usize));
    let at = number(60, 4);
    match d.get(at..at.saturating_add(4)) {
        Some(b"PE\0\0") => match (number(at + 4, 2), number(at + 92, 2)) {
            (_, 1 | 10..=13) => Ok(None),
            (0x8664 | 0x14c, 3) => Ok(Some(Windows::Console)),
            (0x8664 | 0x14c, _) => Ok(Some(Windows::Window)),
            _ => Err("It is built for another kind of processor. Look for the x64 or x86 version.".into()),
        },
        // Windows 3.1
        Some([b'N', b'E', ..]) => Ok(Some(Windows::Window)),
        _ => Err("It is a program for DOS, or damaged. DOS programs run in DOSBox: type “sudo apt install dosbox” in Terminal.".into()),
    }
}

fn inspect(path: &Path) -> Result<Found, String> {
    let mut magic = [0u8; 20];
    let mut file = fs::File::open(path).map_err(|e| e.to_string())?;
    let read = file.read(&mut magic).map_err(|e| e.to_string())?;
    let text = path.to_string_lossy().into_owned();
    let length = file.metadata().map_err(|e| e.to_string())?.len();
    let size = bytes(length);
    let file_name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let ending = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    if magic.starts_with(b"!<arch>\n") {
        let field = |f: &str| breteus_ui::run(&["dpkg-deb", "-f", &text, f]).map(|s| s.trim().to_string());
        let arch = field("Architecture")?;
        let own = breteus_ui::run(&["dpkg", "--print-architecture"])?;
        if arch != "all" && arch != own.trim() { return Err(format!("It is built for {arch}; this computer needs {}.", own.trim())); }
        // The daemon works on a copy; the rest is for package lists and dependencies.
        let needs = field("Installed-Size")?.parse::<u64>().unwrap_or(0) * 1024 + length + 200 * MB;
        return Ok(Found::Package(Package { kind: Kind::Deb, path: path.into(), name: field("Package")?, version: field("Version")?, publisher: field("Maintainer")?, size, needs,
            about: field("Description")?.lines().next().unwrap_or_default().into(), warning: "Its scripts run as administrator during installation. The publisher name is not verified.".into() }));
    }
    if read == 20 && magic.starts_with(b"\x7fELF") {
        if magic[8..10] != *b"AI" && !runs(path, &magic) { return Ok(Found::Other(path.into())); }
        // ELF e_machine; 62 is x86-64 and 3 is 32-bit x86.
        if ![62, 3].contains(&u16::from_le_bytes([magic[18], magic[19]])) { return Err("It is built for another kind of processor. Look for the x86_64 version.".into()); }
        if magic[8..10] != *b"AI" { return Ok(Found::Program(path.into())); }
        return Ok(Found::Package(Package { kind: Kind::AppImage, path: path.into(), name: file_name, version: String::new(), publisher: String::new(), size, needs: length + 20 * MB,
            about: "Self-contained app. It is copied to ~/Applications.".into(), warning: "AppImages run with your full account access and are not verified.".into() }));
    }
    if magic.starts_with(b"#!") { return Ok(Found::Script(path.into())); }
    // Libraries, drivers and control panel items have the same mark as programs.
    if ending == "msi" { return Ok(Found::Windows(path.into(), Windows::Installer)); }
    if magic.starts_with(b"MZ") && ["exe", "scr", "com", ""].contains(&ending.as_str()) { return Ok(windows_kind(path)?.map_or(Found::Other(path.into()), |k| Found::Windows(path.into(), k))); }
    // The first Flatpak brings a runtime of about 2 GB.
    let runtime = if breteus_ui::run(&["flatpak", "list", "--runtime", "--columns=application"]).unwrap_or_default().trim().is_empty() { 2300 * MB } else { 300 * MB };
    let sandboxed = "Runs in a sandbox. Review its permissions in Settings.";
    if magic.starts_with(b"flatpak\0") {
        return Ok(Found::Package(Package { kind: Kind::FlatpakBundle, path: path.into(), name: file_name, version: String::new(), publisher: String::new(), size, about: "Flatpak app".into(), warning: sandboxed.into(), needs: runtime + 3 * length }));
    }
    let key = glib::KeyFile::new();
    if key.load_from_file(path, glib::KeyFileFlags::NONE).is_ok() && key.has_group("Flatpak Ref") {
        let get = |k: &str| key.string("Flatpak Ref", k).map(|s| s.to_string()).unwrap_or_default();
        return Ok(Found::Package(Package { kind: Kind::FlatpakRef, path: path.into(), name: get("Name"), version: get("Branch"), publisher: get("Url"), size: String::new(), about: get("Title"), warning: sandboxed.into(), needs: runtime }));
    }
    Ok(Found::Other(path.into()))
}

fn free_space() -> u64 {
    gio::File::for_path("/").query_filesystem_info("filesystem::free", gio::Cancellable::NONE).map_or(u64::MAX, |i| i.attribute_uint64("filesystem::free"))
}
/// Say so before anything is half installed. The live session keeps every file in memory, so there it happens soon.
fn fits(name: &str, needs: u64) -> bool {
    let free = free_space();
    if needs <= free { return true; }
    let live = Path::new(LIVE).exists();
    let text = format!("It needs about {} and {} is free.{}", bytes(needs), bytes(free),
        if live { " This is the live session: it keeps apps in memory and forgets them at shutdown. Install Breteus to a disk first, then install apps there." } else { "" });
    let buttons: &[(&str, &str)] = if live { &[("Close", ""), ("Install Breteus", "suggested")] } else { &[("OK", "suggested")] };
    dialog(None, "Install app", &format!("Not enough space for {name}"), &text, None, buttons, move |i| if live && i == Some(1) { launch(&["breteus-installer"]) });
    false
}

fn ask(p: Package) {
    if !fits(&p.name, p.needs) { return; }
    let grid = gtk::Grid::builder().column_spacing(16).row_spacing(4).build();
    let rows = [("Version", &p.version), ("Publisher", &p.publisher), ("Size", &p.size)];
    for (i, (k, v)) in rows.into_iter().filter(|r| !r.1.is_empty()).enumerate() {
        grid.attach(&label(k, &["mono", "muted"]), 0, i as i32, 1, 1);
        let value = wrapped(v, &["mono"]);
        value.set_max_width_chars(36);
        value.set_hexpand(true);
        grid.attach(&value, 1, i as i32, 1, 1);
    }
    let warning = wrapped(&p.warning, &["body-sm", "warning-text"]);
    warning.set_max_width_chars(44);
    let extra = vbox!(12; grid, warning);
    if Path::new(LIVE).exists() {
        let note = wrapped("Live session: the app is gone after a restart. Install Breteus to a disk to keep apps.", &["body-sm", "muted"]);
        note.set_max_width_chars(44);
        extra.append(&note);
    }
    let (name, about) = (p.name.clone(), p.about.clone());
    dialog(None, "Install app", &format!("Install {name}?"), &about, Some(extra.upcast_ref()), &[("Cancel", ""), ("Look inside", ""), ("Install", "suggested")], move |i| match i { Some(1) => look_inside(&p.path), Some(2) => install(p.clone()), _ => {} });
}

/// Window with a moving bar and the latest line of output.
fn progress_window(title: &str) -> (gtk::Window, gtk::Label) {
    let bar = gtk::ProgressBar::builder().pulse_step(0.08).build();
    let line = ellipsized("Starting…", &["mono", "muted"]);
    let win = gtk::Window::builder().title("Installing").default_width(420).resizable(false).build();
    if let Some(app) = gio::Application::default().and_downcast::<gtk::Application>() { win.set_application(Some(&app)); }
    let content = vbox!(12; label(title, &["title"]), bar, line);
    content.add_css_class("auth");
    win.set_child(Some(&content));
    win.set_deletable(false);
    win.present();
    glib::timeout_add_local(std::time::Duration::from_millis(80), glib::clone!(#[weak] bar, #[upgrade_or] glib::ControlFlow::Break, move || { bar.pulse(); glib::ControlFlow::Continue }));
    (win, line)
}

fn install(p: Package) {
    let (win, line) = progress_window(&format!("Installing {}", p.name));
    let name = p.name.clone();
    let before = launchers();
    let done: Rc<dyn Fn(Result<(), String>)> = Rc::new(move |r| match r {
        Err(e) => { alert(None, &format!("{name} was not installed"), &e); win.destroy(); }
        Ok(()) => {
            // GIO notices new launchers a moment after they are written.
            let (name, before, win) = (name.clone(), before.clone(), win.clone());
            glib::timeout_add_seconds_local_once(2, move || { installed(&name, &before); win.destroy(); });
        }
    });
    match p.kind {
        Kind::Deb => daemon(Request::InstallDeb { path: p.path.canonicalize().unwrap_or(p.path).to_string_lossy().into() }, move |l| line.set_text(&l), move |r| done(r.map(drop))),
        Kind::AppImage => background(move || install_appimage(&p.path), move |r| done(r)),
        Kind::FlatpakRef | Kind::FlatpakBundle => {
            line.set_text("Downloading. The first Flatpak also brings its runtime, about 1 GB.");
            let how = if matches!(p.kind, Kind::FlatpakRef) { "--from" } else { "--bundle" };
            run_live(&["flatpak", "install", "--user", "--noninteractive", how, &p.path.to_string_lossy()], move |l| line.set_text(&l), move |r| done(r))
        }
    }
}

fn launchers() -> Vec<gio::AppInfo> { gio::AppInfo::all().into_iter().filter(|a| a.should_show()).collect() }

fn installed(name: &str, before: &[gio::AppInfo]) {
    let new = launchers().into_iter().find(|a| !before.iter().any(|b| b.id() == a.id()));
    let Some(app) = new else { return alert(None, &format!("{name} is installed"), "Find it in the Start menu.") };
    dialog(None, "Breteus", &format!("{} is installed", app.display_name()), "It is in the Start menu. Right-click it there to pin it to Home, the taskbar or Start.", None, &[("Close", ""), ("Open", "suggested")], move |i| if i == Some(1) && let Err(e) = app.launch(&[], gio::AppLaunchContext::NONE) { alert(None, "The app did not start", e.message()); });
}

// ---- Programs, scripts and Windows programs ----

fn name_of(path: &Path) -> String { path.file_name().unwrap_or_default().to_string_lossy().into_owned() }

/// Why a Windows program did not start, from what Wine reports. Many end with an error code for no reason worth showing.
fn windows_reason(log: &str) -> Option<String> {
    if let Some(library) = log.lines().find_map(|l| l.split_once(":import_dll Library ")?.1.split(' ').next()) {
        let common = ["msvc", "vcruntime", "mfc", "vcomp", "concrt"].iter().any(|p| library.to_lowercase().starts_with(p));
        return Some(format!("It needs {library}, which is not here.{}", if common { " It is part of the Visual C++ Redistributable from Microsoft: download that, open it, and try again." } else { "" }));
    }
    log.lines().rfind(|l| l.starts_with("wine: ") || l.contains("could not be started") || l.contains("Bad EXE format")).map(|l| l.trim_start_matches("wine: ").to_string())
}

/// Start a program in its own folder. An error within the first seconds, such as a missing library, is worth showing.
fn start(argv: Vec<String>, folder: PathBuf, name: String) {
    let windows = argv[0] == "wine";
    let hold = gio::Application::default().map(|a| a.hold());
    background(move || {
        let log = glib::user_cache_dir().join("breteus/last-program.log");
        let _ = fs::create_dir_all(log.parent().expect("has parent"));
        let out = fs::File::create(&log).map_err(|e| e.to_string())?;
        let mut child = Command::new(&argv[0]).args(&argv[1..]).current_dir(folder).stdin(Stdio::null()).stdout(Stdio::null()).stderr(out).spawn().map_err(|e| e.to_string())?;
        for _ in 0..if windows { 200 } else { 30 } {
            std::thread::sleep(std::time::Duration::from_millis(100));
            match child.try_wait() {
                Ok(Some(s)) if !s.success() && windows => return windows_reason(&String::from_utf8_lossy(&fs::read(&log).unwrap_or_default())).map_or(Ok(()), Err),
                Ok(Some(s)) if !s.success() => return Err(String::from_utf8_lossy(&fs::read(&log).unwrap_or_default()).lines().rfind(|l| !l.trim().is_empty()).unwrap_or("It gave no reason.").to_string()),
                Ok(Some(_)) => break,
                _ => {}
            }
        }
        Ok(())
    }, move |r: Result<(), String>| { if let Err(e) = r { alert(None, &format!("{name} did not start"), &e); } drop(hold); });
}

fn executable(path: &Path) -> Result<(), String> {
    let mode = fs::metadata(path).map_err(|e| e.to_string())?.permissions().mode();
    fs::set_permissions(path, fs::Permissions::from_mode(mode | 0o100)).map_err(|e| e.to_string())
}
fn in_terminal(path: &Path) {
    let folder = path.parent().unwrap_or(Path::new("/")).to_string_lossy().into_owned();
    launch(&["breteus-terminal", "--working-directory", &folder, "-e", &path.to_string_lossy()]);
}

fn ask_program(path: PathBuf) {
    let keep = gtk::CheckButton::with_label("Add it to the Start menu");
    let read = keep.clone();
    let win = dialog(None, "Run program", &format!("Run {}?", name_of(&path)), "It runs with your full account access. Only run programs from people you trust.", Some(keep.upcast_ref()),
        &[("Cancel", ""), ("Look inside", ""), ("Run in Terminal", ""), ("Run", "suggested")], move |i| {
        if i == Some(1) { return look_inside(&path); }
        if !matches!(i, Some(2 | 3)) { return; }
        if let Err(e) = executable(&path).and_then(|_| if read.is_active() { register(&path, false) } else { Ok(()) }) { return alert(None, "The program could not be prepared", &e); }
        if i == Some(2) { in_terminal(&path) } else { start(vec![path.to_string_lossy().into()], path.parent().unwrap_or(Path::new("/")).into(), name_of(&path)) }
    });
    // Enter runs it; the tick box would otherwise take the key.
    if let Some(b) = win.default_widget() { b.grab_focus(); }
}

/// Launcher for a program that came without one, such as an unpacked archive.
fn register(path: &Path, windows: bool) -> Result<(), String> {
    let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let id: String = name.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    let folder = glib::user_data_dir().join("applications");
    fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let (key, group) = (glib::KeyFile::new(), "Desktop Entry");
    for (k, v) in [("Type", "Application"), ("Name", &name), ("Exec", &format!("{}{}", if windows { "wine " } else { "" }, exec_quote(&path.to_string_lossy()))), ("Path", &path.parent().unwrap_or(Path::new("/")).to_string_lossy())] { key.set_string(group, k, v); }
    if windows {
        key.set_string(group, "StartupWMClass", &name_of(path).to_lowercase());
        if let Some(icon) = windows_icon(path, &id) { key.set_string(group, "Icon", &icon.to_string_lossy()); }
    }
    key.save_to_file(folder.join(format!("program-{id}.desktop"))).map_err(|e| e.to_string())
}

fn ask_script(path: PathBuf) {
    dialog(None, "Run script", &format!("Run {}?", name_of(&path)), "A script can change or delete anything your account can. Read it first if you are not sure.", None,
        &[("Cancel", ""), ("Edit", ""), ("Run in Terminal", "suggested")], move |i| match i {
        Some(1) => launch(&["breteus-notepad", &path.to_string_lossy()]),
        Some(2) => match executable(&path) { Ok(()) => in_terminal(&path), Err(e) => alert(None, "The script could not be prepared", &e) },
        _ => {}
    });
}

fn ask_windows(path: PathBuf, kind: Windows) {
    let hold = gio::Application::default().map(|a| a.hold());
    let file = path.clone();
    background(move || windows_facts(&file), move |facts| {
        let get = |k: &str| facts.iter().find(|f| f.0 == k).map(|f| f.1.clone()).unwrap_or_default();
        let grid = gtk::Grid::builder().column_spacing(16).row_spacing(4).build();
        for (i, k) in ["Product", "Version", "Company"].into_iter().filter(|k| !get(k).is_empty()).enumerate() {
            grid.attach(&label(k, &["mono", "muted"]), 0, i as i32, 1, 1);
            let value = ellipsized(&get(k), &["mono"]);
            value.set_max_width_chars(36);
            value.set_hexpand(true);
            grid.attach(&value, 1, i as i32, 1, 1);
        }
        let warning = wrapped("It has full access to your account. Only run programs from people you trust.", &["body-sm", "warning-text"]);
        warning.set_max_width_chars(44);
        let extra = vbox!(12; grid, warning);
        // Installers bring launchers of their own.
        let what = format!("{} {}", name_of(&path), get("Description")).to_lowercase();
        let keep = gtk::CheckButton::with_label("Add it to the Start menu");
        if kind == Windows::Window && !["setup", "install"].iter().any(|w| what.contains(w)) { extra.append(&keep); }
        let query = glib::Uri::escape_string(&path.file_stem().unwrap_or_default().to_string_lossy(), None, false).to_string();
        let win = dialog(None, "Windows program", &format!("Run {}?", name_of(&path)), "It is made for Windows. Many of these programs work here, but not all. A Linux version works better.", Some(extra.upcast_ref()),
            &[("Cancel", ""), ("Look inside", ""), ("Find Linux version", ""), ("Run", "suggested")], move |i| match i {
            Some(1) => look_inside(&path),
            Some(2) => launch(&["google-chrome-stable", &format!("https://flathub.org/apps/search?q={query}")]),
            Some(3) => {
                if keep.is_active() && let Err(e) = register(&path, true) { alert(None, "It was not added to the Start menu", &e); }
                let path = path.clone();
                prepare_windows(move || start_windows(&path, kind));
            }
            _ => {}
        });
        if let Some(b) = win.default_widget() { b.grab_focus(); }
        drop(hold);
    });
}

/// Every user has a Windows folder of their own, which Wine fills before the first program can start.
fn prepare_windows(then: impl FnOnce() + 'static) {
    // Written last, so an interrupted setup starts again.
    let ready = glib::home_dir().join(".wine/.breteus-ready");
    if ready.exists() { return then(); }
    if !fits("Windows programs", 800 * MB) { return; }
    let (win, line) = progress_window("Getting ready for Windows programs");
    line.set_text("Only the first time. It takes a minute or two.");
    background(move || run_wine(&["wineboot", "--update"]).and_then(|_| fs::write(&ready, "").map_err(|e| e.to_string())), move |r| {
        match r { Ok(_) => then(), Err(e) => { alert(None, "Windows programs cannot run yet", &e); } }
        win.destroy();
    });
}

fn start_windows(path: &Path, kind: Windows) {
    let (file, folder) = (path.to_string_lossy().into_owned(), path.parent().unwrap_or(Path::new("/")));
    match kind {
        Windows::Window => start(vec!["wine".into(), file], folder.into(), name_of(path)),
        Windows::Installer => start(vec!["wine".into(), "msiexec".into(), "/i".into(), file], folder.into(), name_of(path)),
        // The shell stays, so that the output can be read.
        Windows::Console => launch(&["breteus-terminal", "--working-directory", &folder.to_string_lossy(), "-e", "bash", "-c", "wine \"$0\"; exec bash", &file]),
    }
}

/// The largest icon inside a Windows program, as a file of its own.
fn windows_icon(path: &Path, id: &str) -> Option<PathBuf> {
    let work = glib::user_cache_dir().join(format!("breteus/icon-{}", std::process::id()));
    fs::create_dir_all(&work).ok()?;
    let _ = breteus_ui::run(&["7z", "e", "-tPE", "-y", "-r", &format!("-o{}", work.display()), "--", &path.to_string_lossy(), "*.ico"]);
    let largest = fs::read_dir(&work).ok()?.flatten().filter_map(|e| Some((e.metadata().ok()?.len(), e.path()))).max();
    let icon = glib::user_data_dir().join("icons/windows").join(format!("{id}.ico"));
    let saved = largest.is_some_and(|(_, from)| fs::create_dir_all(icon.parent().expect("has parent")).and_then(|_| fs::copy(from, &icon)).is_ok());
    let _ = fs::remove_dir_all(&work);
    saved.then_some(icon)
}

/// Copy to ~/Applications and register the launcher and icon packed inside.
fn install_appimage(source: &Path) -> Result<(), String> {
    let err = |e: std::io::Error| e.to_string();
    let name = source.file_name().ok_or("bad file name")?.to_string_lossy().into_owned();
    let apps = glib::home_dir().join("Applications");
    fs::create_dir_all(&apps).map_err(err)?;
    let target = apps.join(&name);
    if source.canonicalize().map_err(err)? != target.canonicalize().unwrap_or_default() { fs::copy(source, &target).map_err(err)?; }
    fs::set_permissions(&target, fs::Permissions::from_mode(0o755)).map_err(err)?;

    let work = glib::user_cache_dir().join(format!("breteus/appimage-{}", std::process::id()));
    fs::create_dir_all(&work).map_err(err)?;
    let result = (|| {
        // Extraction needs no FUSE. Patterns that match nothing are fine.
        let unpack = |pattern: &str| { let _ = std::process::Command::new(&target).args(["--appimage-extract", pattern]).current_dir(&work).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status(); };
        for pattern in ["*.desktop", "*.png", "*.svg", ".DirIcon"] { unpack(pattern); }
        let root = work.join("squashfs-root");
        let files: Vec<PathBuf> = fs::read_dir(&root).into_iter().flatten().flatten().map(|e| e.path()).collect();
        // These are often links to files deeper inside, which the patterns above leave out.
        for file in &files {
            let mut link = file.clone();
            for _ in 0..4 {
                let Ok(to) = fs::read_link(&link) else { break };
                if to.is_absolute() { break; }
                link = link.parent().expect("inside root").join(to);
                if fs::symlink_metadata(&link).is_err() && let Ok(inner) = link.strip_prefix(&root) { unpack(&inner.to_string_lossy()); }
            }
        }
        let id: String = Path::new(&name).file_stem().unwrap_or_default().to_string_lossy().chars().map(|c| if c.is_ascii_alphanumeric() || "-_.".contains(c) { c } else { '-' }).collect();
        let key = glib::KeyFile::new();
        let group = "Desktop Entry";
        if let Some(d) = files.iter().find(|f| f.extension().is_some_and(|e| e == "desktop") && f.exists()) { key.load_from_file(d, glib::KeyFileFlags::KEEP_TRANSLATIONS).map_err(|e| e.to_string())?; }
        else { key.set_string(group, "Type", "Application"); key.set_string(group, "Name", &id); }
        let wanted = key.string(group, "Icon").unwrap_or_default();
        let pictures = || files.iter().filter(|f| f.is_file() && f.extension().is_some_and(|e| e == "png" || e == "svg"));
        let icon = pictures().find(|f| f.file_stem().is_some_and(|s| s.to_string_lossy() == wanted.as_str())).or_else(|| pictures().next()).cloned();
        if let Some(i) = icon {
            let dst = glib::user_data_dir().join("icons/appimage").join(format!("{id}.{}", i.extension().unwrap_or_default().to_string_lossy()));
            fs::create_dir_all(dst.parent().expect("has parent")).map_err(err)?;
            fs::copy(&i, &dst).map_err(err)?;
            key.set_string(group, "Icon", &dst.to_string_lossy());
        }
        // Keep the app's own arguments, pointing at the installed copy.
        let args = key.string(group, "Exec").map(|e| e.split_once(' ').map(|a| a.1.to_string()).unwrap_or_default()).unwrap_or_default();
        key.set_string(group, "Exec", format!("{} {args}", exec_quote(&target.to_string_lossy())).trim());
        let _ = key.remove_key(group, "TryExec");
        let launcher = glib::user_data_dir().join("applications").join(format!("appimage-{id}.desktop"));
        fs::create_dir_all(launcher.parent().expect("has parent")).map_err(err)?;
        key.save_to_file(&launcher).map_err(|e| e.to_string())
    })();
    let _ = fs::remove_dir_all(&work);
    result
}

/// Quote one argument by the Desktop Entry rules.
fn exec_quote(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c { '"' | '`' | '$' | '\\' => { out.push('\\'); out.push(c) } '%' => out.push_str("%%"), c => out.push(c) }
    }
    out + "\""
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoting() { assert_eq!(exec_quote("/home/a b/100%$x.AppImage"), "\"/home/a b/100%%\\$x.AppImage\""); }

    #[test]
    fn knows_file_kinds() {
        let dir = std::env::temp_dir().join(format!("breteus-kinds-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let put = |name: &str, data: &[u8]| { let f = dir.join(name); fs::write(&f, data).unwrap(); inspect(&f) };
        let elf = |kind: u8, machine: u8| { let mut d = b"\x7fELF\x02\x01\x01".to_vec(); d.resize(16, 0); d.extend([kind, 0]); d.extend([machine, 0, 0, 0]); d };
        // A DOS header of 64 bytes that names the place of the real one, then processor and kind.
        let pe = |machine: u16, kind: u8| { let mut d = vec![0; 200]; d[..2].copy_from_slice(b"MZ"); d[60] = 64; d[64..66].copy_from_slice(b"PE"); d[68..70].copy_from_slice(&machine.to_le_bytes()); d[156] = kind; d };
        for (name, data, want) in [("setup.exe", pe(0x14c, 2), Windows::Window), ("tool.exe", pe(0x8664, 3), Windows::Console), ("app.msi", b"\xd0\xcf\x11\xe0".to_vec(), Windows::Installer)] {
            assert!(matches!(put(name, &data), Ok(Found::Windows(_, k)) if k == want), "{name}");
        }
        assert!(put("arm.exe", &pe(0xaa64, 2)).is_err_and(|e| e.contains("processor")));
        assert!(put("game.exe", b"MZ\x90\0\x03\0\0\0\x04\0\0\0\xff\xff\0\0\xb8\0\0\0").is_err_and(|e| e.contains("DOS")));
        assert!(matches!(put("boot.exe", &pe(0x8664, 10)), Ok(Found::Other(_))));
        assert!(matches!(put("install.sh", b"#!/bin/sh\necho hi\n"), Ok(Found::Script(_))));
        assert!(matches!(put("tool", &elf(2, 62)), Ok(Found::Program(_))));
        assert!(put("arm-tool", &elf(2, 183)).is_err_and(|e| e.contains("processor")));
        let mut library = elf(3, 62);
        library.resize(200, 0);
        assert!(matches!(put("libx.so", &library), Ok(Found::Other(_))));
        // One program header right after a header of 64 bytes, naming a loader.
        library[32] = 64; library[54] = 56; library[56] = 1; library[64] = 3;
        assert!(matches!(put("app", &library), Ok(Found::Program(_))));
        assert!(matches!(put("module.ko", &elf(1, 62)), Ok(Found::Other(_))));
        for other in ["app.rpm", "disk.iso", "x.dll"] { assert!(matches!(put(other, b"MZ\0\0"), Ok(Found::Other(_)))); }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn explains_windows_errors() {
        let log = "0024:err:module:import_dll Library MSVCP140.dll (which is needed by L\"Z:\\\\a.exe\") not found\n0024:err:module:loader_init Importing dlls failed";
        assert!(windows_reason(log).unwrap().starts_with("It needs MSVCP140.dll, which is not here. It is part of"));
        assert!(windows_reason("0024:err:ole:something went by").is_none());
    }

    #[test]
    fn rejects_other_files() {
        let f = std::env::temp_dir().join(format!("breteus-pkg-{}.deb", std::process::id()));
        fs::write(&f, "just text pretending").unwrap();
        assert!(matches!(inspect(&f), Ok(Found::Other(_))));
        fs::remove_file(f).unwrap();
    }
}
