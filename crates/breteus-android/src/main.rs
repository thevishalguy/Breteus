//! Android apps on Breteus. Waydroid runs a complete Android in a container beside the desktop, without imitating a second computer,
//! so it also works inside a virtual machine. This app sets it up, starts and stops it, and installs .apk and .aab files.
use breteus_apk::About;
use breteus_ipc::Request;
use breteus_ui::{gtk, gtk::{gio, glib, prelude::*}, *};
use std::{cell::Cell, fs, path::{Path, PathBuf}, rc::Rc, time::Duration};

const LIVE: &str = "/run/live/medium";
const GB: u64 = 1_000_000_000;
/// Downloaded 1.1 GB and unpacked 2.2 GB, side by side for a moment.
const SPACE: u64 = 4 * GB;
/// API level of the Android that Waydroid offers: 13.
const LEVEL: u32 = 33;
/// With less memory than this Android starts, but there is little left for its apps.
const MEMORY: u64 = 3 * GB;

fn main() -> glib::ExitCode {
    // `breteus-android --convert app.aab app.apk` makes an app from a bundle without a window.
    if let [_, flag, from, to] = &std::env::args().collect::<Vec<_>>()[..] && flag == "--convert" {
        let done = Work::new().and_then(|w| breteus_apk::from_bundle(Path::new(from), Path::new(to), &w.0, &keys()));
        return match done { Ok(()) => glib::ExitCode::SUCCESS, Err(e) => { eprintln!("{e}"); glib::ExitCode::FAILURE } };
    }
    let app = application("org.breteus.Android", gio::ApplicationFlags::HANDLES_OPEN);
    quit_shortcut(&app);
    app.connect_activate(|app| match app.windows().first() { Some(w) => w.present(), None => { window(app); } });
    app.connect_open(|app, files, _| for f in files {
        let Some(path) = f.path() else { continue };
        let hold = app.hold();
        background(move || examine(&path).map(|a| (path, a)), move |r: Result<(PathBuf, About), String>| { match r { Ok((p, a)) => ask(p, a), Err(e) => alert(None, "This file cannot be opened", &e) } drop(hold); });
    });
    app.run()
}

struct Work(PathBuf);
impl Work { fn new() -> Result<Self, String> { let d = glib::user_cache_dir().join("breteus").join(format!("android-{}", glib::uuid_string_random())); fs::create_dir_all(&d).map_err(|e| e.to_string())?; Ok(Self(d)) } }
impl Drop for Work { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }

fn keys() -> PathBuf { glib::user_data_dir().join("breteus/android") }
fn examine(path: &Path) -> Result<About, String> { let w = Work::new()?; breteus_apk::about(path, &w.0) }

// ---- The container ----

fn ready() -> bool { Path::new("/var/lib/waydroid/images/system.img").exists() && Path::new("/var/lib/waydroid/waydroid.cfg").exists() }

#[derive(Clone, Copy, Debug, PartialEq)]
enum State { Off, Asleep, On }
fn state(status: &str) -> State {
    let field = |k: &str| status.lines().find_map(|l| l.strip_prefix(k)).map(str::trim).unwrap_or_default();
    if field("Session:") != "RUNNING" { State::Off } else if field("Container:") == "FROZEN" { State::Asleep } else { State::On }
}
fn now() -> State { state(&run(&["waydroid", "status"]).unwrap_or_default()) }

/// Its services come up one after the other; only the end of the start counts.
/// The question itself can hang while Android starts, so it gets a limit.
fn booted() -> bool { run(&["timeout", "10", "waydroid", "prop", "get", "sys.boot_completed"]).is_ok_and(|l| l.lines().any(|l| l.trim() == "1")) }

/// Start Android and wait for it, up to five minutes on a slow computer. `say` tells how it goes.
fn wake(say: &dyn Fn(String)) -> Result<(), String> {
    if !ready() { return Err("Android is not set up yet.".into()); }
    if now() == State::Off {
        // As a unit of its own it outlives this window.
        run(&["systemd-run", "--user", "--quiet", "--collect", "--unit=breteus-android", "waydroid", "session", "start"])?;
    }
    let begin = std::time::Instant::now();
    while begin.elapsed().as_secs() < 300 {
        let second = begin.elapsed().as_secs();
        say(format!("Android is starting… {second} s (up to 3 minutes)"));
        if booted() { return Ok(()); }
        if second > 20 && now() == State::Off { return Err("Android stopped while starting. Its messages: journalctl --user -u breteus-android".into()); }
        std::thread::sleep(Duration::from_secs(1));
    }
    Err("Android did not start within five minutes. This computer may have too little memory.".into())
}

#[derive(Clone, Debug, PartialEq)]
struct App { name: String, package: String }
fn apps(list: &str) -> Vec<App> {
    let mut out: Vec<App> = Vec::new();
    let mut name = String::new();
    for l in list.lines() { if let Some(n) = l.strip_prefix("Name: ") { name = n.trim().into(); } else if let Some(p) = l.trim().strip_prefix("packageName: ") { out.push(App { name: std::mem::take(&mut name), package: p.trim().into() }); } }
    out.sort_by_key(|a| a.name.to_lowercase());
    out
}

fn install(path: &Path, package: &str, say: &dyn Fn(String)) -> Result<(), String> {
    let work = Work::new()?;
    let mut apk = path.to_path_buf();
    if breteus_apk::is_bundle(path) {
        say("Turning the bundle into an app…".into());
        apk = work.0.join("app.apk");
        breteus_apk::from_bundle(path, &apk, &work.0, &keys())?;
    }
    wake(say)?;
    say("Installing…".into());
    let path = apk.canonicalize().map_err(|e| e.to_string())?.to_string_lossy().into_owned();
    breteus_ipc::call(&Request::InstallAndroidApp { path }, |_| {}).map(drop).map_err(|e| explain(&e))?;
    // Waydroid writes the entry for the Start menu a moment later.
    for _ in 0..20 { if apps(&run(&["waydroid", "app", "list"]).unwrap_or_default()).iter().any(|a| a.package == package) { break; } std::thread::sleep(Duration::from_millis(500)); }
    Ok(())
}

/// What Android's installer says, in words.
fn explain(message: &str) -> String {
    for (mark, words) in [("NO_MATCHING_ABIS", "It is made only for phone processors (ARM). Look for its x86_64 version."), ("INSUFFICIENT_STORAGE", "There is not enough space for it."), ("OLDER_SDK", "It needs a newer Android than the one here (13)."),
        ("UPDATE_INCOMPATIBLE", "An app of the same name from another maker is installed. Remove that one first."), ("VERSION_DOWNGRADE", "A newer version is installed already."), ("NO_CERTIFICATES", "It is not signed, so Android refuses it."), ("NOT_APK", "The file is damaged."), ("MISSING_SPLIT", "This is only one part of an app that comes in several files. Look for a single, universal .apk.")] { if message.contains(mark) { return words.into(); } }
    message.into()
}

// ---- Windows ----

fn free() -> u64 { gio::File::for_path("/var").query_filesystem_info("filesystem::free", gio::Cancellable::NONE).map_or(0, |i| i.attribute_uint64("filesystem::free")) }
fn memory() -> u64 { fs::read_to_string("/proc/meminfo").unwrap_or_default().lines().find_map(|l| l.strip_prefix("MemTotal:")?.split_whitespace().next()?.parse::<u64>().ok()).unwrap_or(0) * 1024 }

/// Run something slow with a small window that says how far it is.
fn busy(title: &str, work: impl FnOnce(&dyn Fn(String)) -> Result<(), String> + Send + 'static, done: impl FnOnce(Result<(), String>) + 'static) {
    let bar = gtk::ProgressBar::builder().pulse_step(0.08).build();
    let line = ellipsized("Starting…", &["mono", "muted"]);
    let win = gtk::Window::builder().title("Android").default_width(440).resizable(false).build();
    if let Some(app) = gio::Application::default().and_downcast::<gtk::Application>() { win.set_application(Some(&app)); }
    let content = vbox!(12; label(title, &["title"]), bar, line);
    content.add_css_class("auth");
    win.set_child(Some(&content));
    win.set_deletable(false);
    win.present();
    glib::timeout_add_local(Duration::from_millis(80), glib::clone!(#[weak] bar, #[upgrade_or] glib::ControlFlow::Break, move || { bar.pulse(); glib::ControlFlow::Continue }));
    let (tx, rx) = async_channel::unbounded::<String>();
    glib::spawn_future_local(async move { while let Ok(t) = rx.recv().await { line.set_text(&t); } });
    background(move || work(&|t| { let _ = tx.send_blocking(t); }), move |r| { done(r); win.destroy(); });
}

fn ask(path: PathBuf, a: About) {
    if !a.runs_here() {
        let look = path.clone();
        dialog(None, "Android app", &format!("{} is made for phones", a.label), &format!("It has program code only for {}. This computer needs a version for x86_64, or one without such code. F-Droid and many makers offer both.", a.processors.join(" and ")), None,
            &[("Look inside", ""), ("OK", "suggested")], move |i| if i == Some(0) { launch(&["breteus-viewer", &look.to_string_lossy()]) });
        return;
    }
    if a.least > LEVEL { return alert(None, &format!("{} needs a newer Android", a.label), &format!("It is made for {} or later. The one on this computer is {}.", a.android(), breteus_apk::release(LEVEL))); }
    let grid = gtk::Grid::builder().column_spacing(16).row_spacing(4).build();
    let permissions = if a.permissions.is_empty() { "none".into() } else { a.permissions.iter().take(12).map(|p| p.to_lowercase().replace('_', " ")).collect::<Vec<_>>().join(", ") + if a.permissions.len() > 12 { ", …" } else { "" } };
    for (i, (k, v)) in [("Version", &a.version), ("Package", &a.package), ("Needs", &format!("{} or later", a.android())), ("Size", &bytes(fs::metadata(&path).map_or(0, |m| m.len()))), ("May use", &permissions)].into_iter().enumerate() {
        let name = label(k, &["mono", "muted"]);
        name.set_valign(gtk::Align::Start);
        grid.attach(&name, 0, i as i32, 1, 1);
        let value = wrapped(v, &["mono"]);
        value.set_max_width_chars(38);
        value.set_hexpand(true);
        grid.attach(&value, 1, i as i32, 1, 1);
    }
    dialog(None, "Android app", &format!("Install {}?", a.label), "It runs in Android, apart from your files. Its maker is not verified.", Some(grid.upcast_ref()), &[("Cancel", ""), ("Look inside", ""), ("Install", "suggested")], move |i| match i {
        Some(1) => launch(&["breteus-viewer", &path.to_string_lossy()]),
        Some(2) => {
            let (path, a) = (path.clone(), a.clone());
            let go = move || {
                let (package, name, path, open_it) = (a.package.clone(), a.label.clone(), path.clone(), a.package.clone());
                busy(&format!("Installing {name}"), move |say| install(&path, &package, say), move |r| match r {
                    Err(e) => alert(None, &format!("{name} was not installed"), &e),
                    Ok(()) => { dialog(None, "Android app", &format!("{name} is installed"), "It is in the Start menu, too.", None, &[("Close", ""), ("Open", "suggested")], move |i| if i == Some(1) { open(&open_it) }); }
                });
            };
            if ready() { go() } else { set_up(go) }
        }
        _ => {}
    });
}

fn open(package: &str) {
    let package = package.to_string();
    busy("Opening", move |say| { wake(say)?; run(&["waydroid", "app", "launch", &package]).map(drop) }, |r| if let Err(e) = r { alert(None, "The app did not open", &e) });
}

/// Ask for the download, and go on with `then` when Android is there.
fn set_up(then: impl Fn() + 'static) {
    if free() < SPACE {
        let live = Path::new(LIVE).exists();
        let text = format!("Android needs {} and {} is free.{}", bytes(SPACE), bytes(free()), if live { " This is the live session, which keeps everything in memory. Install Breteus to a disk first." } else { "" });
        return alert(None, "Not enough space for Android", &text);
    }
    let mut text = "Breteus downloads Android 13 (LineageOS, 1.1 GB) from the Waydroid project and unpacks it to 2.2 GB. This happens once. Google Play is not included; apps come as .apk or .aab files, for example from f-droid.org.".to_string();
    if memory() < MEMORY { text += &format!("\n\nThis computer has {} of memory. Android wants 3 GB or more and will be slow here.", bytes(memory())); }
    let then = Rc::new(then);
    dialog(None, "Android", "Set up Android?", &text, None, &[("Cancel", ""), ("Set up", "suggested")], move |i| if i == Some(1) {
        let bar = gtk::ProgressBar::new();
        let line = ellipsized("Waiting for permission…", &["mono", "muted"]);
        let win = gtk::Window::builder().title("Android").default_width(480).resizable(false).build();
        if let Some(app) = gio::Application::default().and_downcast::<gtk::Application>() { win.set_application(Some(&app)); }
        let content = vbox!(12; label("Setting up Android", &["title"]), bar, line);
        content.add_css_class("auth");
        win.set_child(Some(&content));
        win.set_deletable(false);
        win.present();
        let then = then.clone();
        daemon(Request::SetUpAndroid, move |l| { if let Some(part) = share(&l) { bar.set_fraction(part); } line.set_text(&l); }, move |r| {
            match r { Ok(_) if ready() => then(), Ok(_) => alert(None, "Android was not set up", "The download is incomplete. Try again."), Err(e) => alert(None, "Android was not set up", &e) }
            win.destroy();
        });
    });
}

/// `[Downloading] 12.3 MB/847.4 MB` as a part of the whole.
fn share(line: &str) -> Option<f64> {
    let mut numbers = line.split("MB").take(2).filter_map(|p| p.split([' ', '/', ']']).rfind(|w| !w.is_empty())?.parse::<f64>().ok());
    let (now, all) = (numbers.next()?, numbers.next()?);
    (all > 0.0).then(|| (now / all).clamp(0.0, 1.0))
}

fn window(app: &gtk::Application) {
    let win = gtk::ApplicationWindow::builder().application(app).title("Android").default_width(640).default_height(560).build();
    let status = label("", &["mono", "muted"]);
    let (add, screen, power) = (button("Install app…", &["suggested"]), button("Android screen", &[]), button("Start", &[]));
    let bar = hbox!(8; expand(status.clone()), power.clone(), screen.clone(), add.clone());
    bar.add_css_class("toolbar");
    let body = vbox!(8;);
    for m in [gtk::Widget::set_margin_top, gtk::Widget::set_margin_bottom, gtk::Widget::set_margin_start, gtk::Widget::set_margin_end] { m(body.upcast_ref(), 16); }
    win.set_child(Some(&vbox!(0; bar, scrolled(&body))));

    let shown = Rc::new(std::cell::RefCell::new(None::<(bool, State, Vec<App>)>));
    let looking = Rc::new(Cell::new(false));
    let refresh: Rc<dyn Fn()> = Rc::new(glib::clone!(#[weak] body, #[weak] status, #[weak] screen, #[weak] power, #[strong] shown, #[strong] looking, move || {
        if looking.replace(true) { return; }
        // A question wakes Android when it rests, so it is asked only once then.
        let known = shown.borrow().as_ref().map(|(_, _, l)| l.clone()).filter(|l| !l.is_empty());
        background(move || {
            let s = if ready() { now() } else { State::Off };
            let ask = || apps(&run(&["timeout", "20", "waydroid", "app", "list"]).unwrap_or_default());
            (ready(), s, match s { State::Off => Vec::new(), State::On => ask(), State::Asleep => known.unwrap_or_else(ask) })
        }, glib::clone!(#[strong] shown, #[strong] looking, move |new| {
            looking.set(false);
            if shown.borrow().as_ref() == Some(&new) { return; }
            let (set, state, list) = &new;
            status.set_text(match (set, state) { (false, _) => "Not set up", (_, State::Off) => "Off", (_, State::Asleep) => "Resting", _ => "On" });
            power.set_visible(*set);
            power.set_label(if *state == State::Off { "Start" } else { "Stop" });
            screen.set_visible(*set);
            clear_box(&body);
            if !set {
                let go = button("Set up Android…", &["suggested"]);
                go.set_halign(gtk::Align::Start);
                go.connect_clicked(|_| set_up(|| {}));
                body.append(&label("Run Android apps", &["headline-md"]));
                body.append(&wrapped("Android runs in a container beside your desktop, and its apps appear in windows and in the Start menu. Open an .apk or .aab file to install it.", &["muted"]));
                body.append(&wrapped("The setup downloads 1.1 GB once. 3 GB of memory or more are recommended. Without a graphics card the processor draws everything, so games are slow.", &["body-sm", "muted"]));
                body.append(&go);
            } else if *state == State::Off {
                body.append(&wrapped("Android is off and takes no memory. It starts by itself when you open or install an app.", &["muted"]));
            } else {
                body.append(&label("Apps", &["title"]));
                for a in list {
                    let start = button("Open", &[]);
                    let gone = icon_button("delete", "Remove this app");
                    start.connect_clicked(glib::clone!(#[strong] a, move |_| open(&a.package)));
                    gone.connect_clicked(glib::clone!(#[strong] a, #[strong] shown, move |b| {
                        let (package, shown) = (a.package.clone(), shown.clone());
                        confirm(window_of(b).as_ref(), &format!("Remove {}?", a.name), "The app and its data are deleted.", "Remove", move || {
                            let (p, shown) = (package.clone(), shown.clone());
                            daemon(Request::RemoveAndroidApp { package: p }, |_| {}, move |r| { shown.take(); if let Err(e) = r { alert(None, "The app was not removed", &e) } });
                        });
                    }));
                    // Android's own parts cannot be removed.
                    gone.set_visible(!["com.android.", "org.lineageos.", "lineageos."].iter().any(|p| a.package.starts_with(p)));
                    body.append(&row(&a.name, &a.package, &hbox!(8; start, gone)));
                }
            }
            shown.replace(Some(new));
        }));
    }));
    refresh();
    glib::timeout_add_seconds_local(3, glib::clone!(#[weak] win, #[strong] refresh, #[upgrade_or] glib::ControlFlow::Break, move || { let _ = win; refresh(); glib::ControlFlow::Continue }));

    power.connect_clicked(glib::clone!(#[strong] refresh, move |b| {
        let after = refresh.clone();
        if b.label().is_some_and(|l| l == "Start") { busy("Starting Android", wake, move |r| { if let Err(e) = r { alert(None, "Android did not start", &e); } after(); }); }
        else { background(|| { run(&["waydroid", "session", "stop"]).map(drop) }, move |r| { if let Err(e) = r { alert(None, "Android did not stop", &e); } after(); }); }
    }));
    screen.connect_clicked(|_| busy("Opening Android", |say| { wake(say)?; launch(&["waydroid", "show-full-ui"]); Ok(()) }, |r| if let Err(e) = r { alert(None, "Android did not start", &e) }));
    add.connect_clicked(|b| {
        let filter = gtk::FileFilter::new();
        filter.set_name(Some("Android apps"));
        for p in ["*.apk", "*.aab"] { filter.add_pattern(p); }
        gtk::FileDialog::builder().title("Choose an Android app").default_filter(&filter).build().open(window_of(b).as_ref(), gio::Cancellable::NONE, move |r| if let Some(p) = r.ok().and_then(|f| f.path()) {
            background(move || examine(&p).map(|a| (p, a)), move |r: Result<(PathBuf, About), String>| match r { Ok((p, a)) => ask(p, a), Err(e) => alert(None, "This file cannot be opened", &e) });
        });
    });
    win.present();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_waydroid() {
        assert_eq!(state("Session:\tSTOPPED\nVendor type:\tMAINLINE"), State::Off);
        assert_eq!(state("Session:\tRUNNING\nContainer:\tRUNNING\nIP address:\tUNKNOWN"), State::On);
        assert_eq!(state("Session:\tRUNNING\nContainer:\tFROZEN"), State::Asleep);
        assert_eq!(state(""), State::Off);
        let list = apps("Name: Files\npackageName: com.android.documentsui\ncategories:\n\tandroid.intent.category.LAUNCHER\nName: Calc\npackageName: org.calc\n");
        assert_eq!(list, [App { name: "Calc".into(), package: "org.calc".into() }, App { name: "Files".into(), package: "com.android.documentsui".into() }]);
    }

    #[test]
    fn progress() {
        assert_eq!(share("[Downloading]  211.86 MB/847.44 MB    12.5 MB/s(approx.)"), Some(0.25));
        assert_eq!(share("Validating system image"), None);
        assert!(explain("Failure [INSTALL_FAILED_NO_MATCHING_ABIS: x]").contains("ARM"));
        assert_eq!(explain("something else"), "something else");
    }
}
