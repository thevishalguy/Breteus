//! Login screen (greetd client) and session lock (`--lock`). Both check passwords through PAM.
use breteus_ui::{gtk, gtk::{gdk, gio, glib, prelude::*}, *};
use greetd_ipc::{AuthMessageType, Request, Response, codec::SyncCodec};
use gtk4_session_lock as lock;
use std::{cell::{Cell, RefCell}, fs, os::unix::net::UnixStream, path::Path, rc::Rc};

#[derive(Clone, Copy, PartialEq)]
enum Mode { Login, Setup, Lock }

struct User { name: String, full: String }

fn main() -> glib::ExitCode {
    let locking = std::env::args().any(|a| a == "--lock");
    let app = application(if locking { "org.breteus.Lock" } else { "org.breteus.Greeter" }, gio::ApplicationFlags::FLAGS_NONE);
    if locking { app.connect_activate(start_lock); } else { app.connect_activate(start_login); }
    app.run_with_args(&[""; 0])
}

fn start_login(app: &gtk::Application) {
    let mode = if Path::new(breteus_ipc::NEEDS_PASSWORD).exists() { Mode::Setup } else { Mode::Login };
    let win = gtk::ApplicationWindow::builder().application(app).title("Breteus login").decorated(false).build();
    win.set_child(Some(&screen(mode, None, Rc::new(|| std::process::exit(0)))));
    win.fullscreen();
    win.present();
}

fn start_lock(app: &gtk::Application) {
    // A second lock request while locked must not start another instance.
    if app.windows().iter().any(|w| w.is_visible()) { return; }
    let instance = lock::Instance::new();
    let hold = Rc::new(RefCell::new(Some(app.hold())));
    let unlocked: Rc<dyn Fn()> = Rc::new(glib::clone!(#[weak] instance, move || instance.unlock()));
    instance.connect_monitor(glib::clone!(#[weak] app, move |i, monitor| {
        let win = gtk::ApplicationWindow::builder().application(&app).title("Locked").build();
        win.set_child(Some(&screen(Mode::Lock, Some(monitor), unlocked.clone())));
        i.assign_window_to_monitor(&win, monitor);
    }));
    instance.connect_failed(|_| { eprintln!("the session is already locked"); std::process::exit(1) });
    instance.connect_unlocked(glib::clone!(#[weak] app, move |_| {
        // Let the compositor see the unlock request before the connection closes.
        gdk::Display::default().expect("no display").sync();
        hold.take();
        app.quit();
    }));
    // The daemon sends this after the login screen has checked this user's password, so it is not asked for twice.
    glib_unix::unix_signal_add_local(10, glib::clone!(#[weak] instance, #[upgrade_or] glib::ControlFlow::Break, move || { instance.unlock(); glib::ControlFlow::Break }));
    if !instance.lock() { eprintln!("this compositor cannot lock the session"); std::process::exit(1); }
    // Keep the lock object alive for the life of the process.
    std::mem::forget(instance);
}

fn users() -> Vec<User> {
    fs::read_to_string("/etc/passwd").unwrap_or_default().lines().filter_map(|l| {
        let f: Vec<&str> = l.split(':').collect();
        let uid: u32 = f.get(2)?.parse().ok()?;
        ((1000..60000).contains(&uid) && !f[6].ends_with("nologin") && !f[6].ends_with("false")).then(|| {
            let full = f[4].split(',').next().unwrap_or_default();
            User { name: f[0].into(), full: if full.is_empty() { f[0].into() } else { full.into() } }
        })
    }).collect()
}

/// People whose session is open, from logind's files.
fn logged_in() -> Vec<String> {
    let files = fs::read_dir("/run/systemd/sessions").into_iter().flatten().flatten().filter_map(|e| fs::read_to_string(e.path()).ok());
    files.filter(|t| t.lines().any(|l| l == "CLASS=user")).filter_map(|t| t.lines().find_map(|l| l.strip_prefix("USER=")).map(String::from)).collect()
}

fn read_trim(path: &str) -> String { fs::read_to_string(path).unwrap_or_default().trim().to_string() }

fn status_icons() -> gtk::Box {
    let status = hbox!(16;);
    let update = glib::clone!(#[weak] status, #[upgrade_or] glib::ControlFlow::Break, move || {
        clear_box(&status);
        let online = fs::read_dir("/sys/class/net").into_iter().flatten().flatten()
            .any(|e| e.file_name() != "lo" && fs::read_to_string(e.path().join("operstate")).is_ok_and(|s| s.trim() == "up"));
        let net = hbox!(4; icon(if online { "lan" } else { "wifi_off" }, 15), label(if online { "Online" } else { "Offline" }, &["mono", "muted"]));
        if online { net.first_child().expect("icon").add_css_class("success-text"); }
        status.append(&net);
        for b in fs::read_dir("/sys/class/power_supply").into_iter().flatten().flatten().filter(|e| e.file_name().to_string_lossy().starts_with("BAT")) {
            let read = |f: &str| read_trim(&b.path().join(f).to_string_lossy());
            let i = icon(if read("status") == "Charging" { "battery_charging_90" } else { "battery_full" }, 15);
            i.add_css_class("accent-text");
            status.append(&hbox!(4; i, label(&format!("{}%", read("capacity")), &["mono"])));
        }
        glib::ControlFlow::Continue
    });
    update();
    glib::timeout_add_seconds_local(10, update);
    status
}

fn screen(mode: Mode, monitor: Option<&gdk::Monitor>, done: Rc<dyn Fn()>) -> gtk::Overlay {
    let overlay = wallpaper(monitor, Some(0.65));

    let square = gtk::Box::builder().css_classes(["square"]).valign(gtk::Align::Center).build();
    let top = hbox!(8; square, expand(label(&if mode == Mode::Lock { user_name() } else { String::new() }, &["mono"])), status_icons());
    top.add_css_class("sysbar");

    let time = label("", &["display"]);
    let date = label("", &["headline-md", "muted"]);
    time.set_xalign(0.5);
    date.set_xalign(0.5);
    let tick = glib::clone!(#[weak] time, #[weak] date, #[upgrade_or] glib::ControlFlow::Break, move || {
        if let Ok(now) = glib::DateTime::now_local() {
            time.set_text(&now.format("%H:%M").unwrap_or_default());
            date.set_text(&now.format("%A, %B %-e").unwrap_or_default());
        }
        glib::ControlFlow::Continue
    });
    tick();
    glib::timeout_add_seconds_local(1, tick);

    let center = vbox!(32; vbox!(4; time, date), card(mode, done));
    center.set_halign(gtk::Align::Center);
    center.set_valign(gtk::Align::Center);
    center.set_vexpand(true);

    let bottom = hbox!(12; expand(label(&read_trim("/etc/hostname"), &["mono", "muted"])));
    for (name, text, verb) in [("bedtime", "Sleep", "suspend"), ("restart_alt", "Restart", "reboot"), ("power_settings_new", "Shut Down", "poweroff")] {
        let b = gtk::Button::builder().child(&hbox!(4; icon(name, 16), label(text, &[]))).css_classes(["flat"]).valign(gtk::Align::Center).build();
        b.connect_clicked(move |_| launch(&["systemctl", verb]));
        bottom.append(&b);
    }
    bottom.add_css_class("statusbar");
    bottom.set_height_request(48);
    overlay.add_overlay(&vbox!(0; top, center, bottom));
    overlay
}

fn card(mode: Mode, done: Rc<dyn Fn()>) -> gtk::Box {
    let list = Rc::new(if mode == Mode::Lock { users().into_iter().filter(|u| u.name == user_name()).collect() } else { users() });
    let open = if mode == Mode::Login { logged_in() } else { Vec::new() };
    // After "Switch user" most likely somebody comes who is not logged in yet.
    let selected = Rc::new(Cell::new(list.iter().position(|u| !open.contains(&u.name)).unwrap_or(0)));
    let about = move |u: &User, host: &str| format!("{}@{host}{}", u.name, if open.contains(&u.name) { " · logged in" } else { "" });
    let host = read_trim("/etc/hostname");
    let who = list.get(selected.get()).map(|u| u.full.clone()).unwrap_or_else(user_name);
    let login_of = glib::clone!(#[strong] list, #[strong] selected, move || list.get(selected.get()).map(|u| u.name.clone()).unwrap_or_else(user_name));

    let face = avatar(&who, false);
    let name = label(&who, &["title"]);
    let sub = label(&list.get(selected.get()).map_or_else(|| format!("{}@{host}", login_of()), |u| about(u, &host)), &["mono", "muted"]);
    let badge = icon("lock", 20);
    badge.add_css_class("accent-text");
    let head = hbox!(12; face, expand(vbox!(0; name, sub)), badge);

    let caption = label(if mode == Mode::Setup { "Choose a password for this session" } else { "Password" }, &["label", "muted"]);
    let entry = gtk::PasswordEntry::builder().show_peek_icon(true).placeholder_text("Enter password").hexpand(true).build();
    entry.update_property(&[gtk::accessible::Property::Label("Password")]);
    let again = gtk::PasswordEntry::builder().show_peek_icon(true).placeholder_text("Repeat password").visible(mode == Mode::Setup).build();
    again.update_property(&[gtk::accessible::Property::Label("Repeat password")]);
    let hint = wrapped(if mode == Mode::Setup { "At least 8 characters. It is forgotten when the live system shuts down." } else { "" }, &["mono", "muted"]);
    let submit = expand(button(match mode { Mode::Login => "Log In", Mode::Setup => "Set Password and Log In", Mode::Lock => "Unlock" }, &["suggested"]));
    let actions = hbox!(12;);
    if mode == Mode::Login && list.len() > 1 {
        let switch = button("Switch User", &[]);
        switch.connect_clicked(glib::clone!(#[weak] face, #[weak] name, #[weak] sub, #[weak] entry, #[strong] list, #[strong] selected, #[strong] host, move |_| {
            selected.set((selected.get() + 1) % list.len());
            let u = &list[selected.get()];
            face.set_text(&initials(&u.full));
            name.set_text(&u.full);
            sub.set_text(&about(u, &host));
            entry.set_text("");
            entry.grab_focus();
        }));
        actions.append(&switch);
    }
    actions.append(&submit);

    let card = vbox!(16; head, gtk::Separator::new(gtk::Orientation::Horizontal), vbox!(4; caption, entry, again, hint), actions);
    card.set_size_request(448, -1);
    card.set_halign(gtk::Align::Center);
    card.set_css_classes(&["panel", "auth"]);

    // Caps Lock warning.
    if let Some(keyboard) = gdk::Display::default().and_then(|d| d.default_seat()).and_then(|s| s.keyboard()) {
        let normal = hint.text();
        let show = glib::clone!(#[weak] hint, move |k: &gdk::Device| {
            if k.is_caps_locked() { hint.set_text("Caps Lock is on"); hint.add_css_class("warning-text"); }
            else if hint.has_css_class("warning-text") { hint.set_text(&normal); hint.remove_css_class("warning-text"); }
        });
        show(&keyboard);
        keyboard.connect_caps_lock_state_notify(show);
    }

    let fail = glib::clone!(#[weak] card, #[weak] entry, #[weak] again, #[weak] hint, #[weak] submit, move |message: &str| {
        hint.set_text(message);
        hint.add_css_class("error-text");
        if message.is_empty() { hint.remove_css_class("error-text"); }
        for e in [&entry, &again] { e.set_text(""); e.set_sensitive(true); }
        submit.set_sensitive(true);
        entry.grab_focus();
        if message.is_empty() { return; }
        card.add_css_class("shake");
        glib::timeout_add_local_once(std::time::Duration::from_millis(260), move || card.remove_css_class("shake"));
    });
    let go = glib::clone!(#[weak] entry, #[weak] again, #[weak] submit, #[weak] hint, move || {
        let password = entry.text().to_string();
        if password.is_empty() || !submit.is_sensitive() { return; }
        if mode == Mode::Setup {
            if let Err(e) = breteus_ipc::check_password(&password) { return fail(e); }
            if again.text() != password { return fail("The two passwords differ"); }
        }
        for e in [&entry, &again] { e.set_sensitive(false); }
        submit.set_sensitive(false);
        hint.remove_css_class("error-text");
        hint.set_text("Checking…");
        let user = login_of();
        let (done, fail) = (done.clone(), fail.clone());
        background(move || match mode {
            Mode::Lock => breteus_ipc::authenticate("breteus-lock", &user, &password).map(|_| true).map_err(|_| "Wrong password".to_string()),
            Mode::Login => login(&user, &password),
            Mode::Setup => breteus_ipc::call(&breteus_ipc::Request::SetInitialPassword { password: password.clone() }, |_| {}).and_then(|_| login(&user, &password)),
        }, move |r| match r {
            Ok(true) => done(),
            // The user's open session is on the screen now; this one waits for the next person.
            Ok(false) => fail(""),
            Err(e) => fail(&e),
        });
    });
    submit.connect_clicked(glib::clone!(#[strong] go, move |_| go()));
    again.connect_activate(glib::clone!(#[strong] go, move |_| go()));
    entry.connect_activate(glib::clone!(#[weak] again, move |_| if mode == Mode::Setup && again.text().is_empty() { again.grab_focus(); } else { go() }));
    entry.connect_map(|e| { e.grab_focus(); });
    card
}

/// Run one greetd conversation; greetd starts the desktop after this process exits. `false` if the user's open session came back instead.
fn login(user: &str, password: &str) -> Result<bool, String> {
    let path = std::env::var("GREETD_SOCK").map_err(|_| "The login service is not running")?;
    let mut stream = UnixStream::connect(path).map_err(|e| e.to_string())?;
    let mut ask = |r: Request| -> Result<Response, String> {
        r.write_to(&mut stream).map_err(|e| e.to_string())?;
        Response::read_from(&mut stream).map_err(|e| e.to_string())
    };
    let mut response = ask(Request::CreateSession { username: user.into() })?;
    loop {
        response = match response {
            Response::AuthMessage { auth_message_type: AuthMessageType::Secret | AuthMessageType::Visible, .. } =>
                ask(Request::PostAuthMessageResponse { response: Some(password.into()) })?,
            Response::AuthMessage { .. } => ask(Request::PostAuthMessageResponse { response: None })?,
            Response::Success => break,
            Response::Error { error_type, description } => {
                let _ = ask(Request::CancelSession);
                return Err(if matches!(error_type, greetd_ipc::ErrorType::AuthError) { "Wrong password".into() } else { description });
            }
        };
    }
    match breteus_ipc::call(&breteus_ipc::Request::ResumeSession { user: user.into() }, |_| {}) {
        Ok(Some(true)) => { let _ = ask(Request::CancelSession); return Ok(false); }
        Ok(_) => {}
        // A second session is better than none.
        Err(e) => eprintln!("open sessions: {e}"),
    }
    match ask(Request::StartSession { cmd: vec!["breteus-compositor".into(), "--desktop".into()], env: Vec::new() })? {
        Response::Success => Ok(true),
        Response::Error { description, .. } => Err(description),
        other => Err(format!("unexpected reply: {other:?}")),
    }
}
