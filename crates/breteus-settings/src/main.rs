//! System Settings: sidebar of pages. Every control reads the live system and writes to it.
mod apps;
mod devices;
mod firewall;
mod network;
mod personal;
mod security;
mod system;
mod time;

use breteus_ui::{gtk, gtk::{gio, glib, prelude::*}, *};
use std::{collections::HashMap, rc::Rc};

type Build = fn() -> gtk::Widget;
const PAGES: [(&str, &str, &str, Build); 14] = [
    ("personalization", "palette", "Personalization", personal::page),
    ("network", "wifi", "Network", network::page),
    ("bluetooth", "bluetooth", "Bluetooth", network::bluetooth),
    ("sound", "volume_up", "Sound", devices::sound),
    ("displays", "desktop_windows", "Displays", devices::displays),
    ("time", "calendar_month", "Date, Time & Location", time::page),
    ("input", "keyboard", "Keyboard & Pointer", devices::input),
    ("security", "verified_user", "Security & Privacy", security::page),
    ("firewall", "firewall", "Firewall", firewall::page),
    ("permissions", "shield_lock", "App Permissions", security::permissions),
    ("users", "manage_accounts", "Users", security::users),
    ("apps", "apps", "Apps & Startup", apps::page),
    ("advanced", "code", "Advanced Config", personal::advanced),
    ("about", "info", "System & About", system::page),
];

fn main() -> glib::ExitCode {
    let app = application("org.breteus.Settings", gio::ApplicationFlags::HANDLES_COMMAND_LINE);
    quit_shortcut(&app);
    app.connect_command_line(|app, line| {
        let args = line.arguments();
        let page = args.iter().position(|a| a == "--page").and_then(|i| args.get(i + 1)).map(|p| p.to_string_lossy().into_owned());
        if app.windows().is_empty() { window(app); }
        if let Some(w) = app.windows().first() {
            if let Some(p) = page { let _ = w.activate_action("win.page", Some(&p.to_variant())); }
            w.present();
        }
        glib::ExitCode::SUCCESS
    });
    app.run()
}

fn window(app: &gtk::Application) {
    let win = gtk::ApplicationWindow::builder().application(app).title("Settings").default_width(1000).default_height(680).build();
    let side = gtk::ListBox::builder().css_classes(["sidebar"]).width_request(240).build();
    for (_, i, title, _) in PAGES { side.append(&hbox!(8; icon(i, 18), label(title, &[]))); }
    let stack = gtk::Stack::builder().hexpand(true).build();
    let trail = label("", &["mono"]);
    let bar = hbox!(8; trail);
    bar.add_css_class("toolbar");
    let nav = gtk::ScrolledWindow::builder().child(&side).hscrollbar_policy(gtk::PolicyType::Never).build();
    win.set_child(Some(&vbox!(0; bar, hbox!(0; nav, stack))));
    // Pages query hardware, so each is built when first opened.
    side.connect_row_selected(glib::clone!(#[weak] stack, move |_, r| {
        let Some((id, _, title, build)) = r.and_then(|r| PAGES.get(r.index() as usize)) else { return };
        if stack.child_by_name(id).is_none() {
            let page = build();
            for m in [gtk::Widget::set_margin_top, gtk::Widget::set_margin_bottom, gtk::Widget::set_margin_start, gtk::Widget::set_margin_end] { m(&page, 16); }
            let s = scrolled(&page);
            s.set_propagate_natural_height(false);
            stack.add_named(&s, Some(id));
        }
        stack.set_visible_child_name(id);
        trail.set_text(&format!("Settings › {title}"));
    }));
    let go = gio::SimpleAction::new("page", Some(glib::VariantTy::STRING));
    go.connect_activate(glib::clone!(#[weak] side, move |_, v| if let Some(i) = v.and_then(|v| v.str()).and_then(|v| PAGES.iter().position(|p| p.0 == v)) { side.select_row(side.row_at_index(i as i32).as_ref()); }));
    win.add_action(&go);
    side.select_row(side.row_at_index(0).as_ref());
}

// ---- Helpers shared by the pages ----

pub fn heading(text: &str) -> gtk::Label { let l = label(text, &["title"]); l.set_margin_top(8); l }

/// Save one change to the user's theme file; every Breteus process follows it.
pub fn save(near: &impl IsA<gtk::Widget>, change: impl FnOnce(&mut breteus_config::Config)) {
    if let Err(e) = breteus_config::Config::update(change) { alert(window_of(near).as_ref(), "Could not save the setting", &e.to_string()); }
    reload_config();
}

/// Switch whose real state is read on a thread and written through `set`; it falls back to the real state on failure.
pub fn live_switch(get: impl Fn() -> Result<bool, String> + Send + Sync + 'static, set: impl Fn(bool, Rc<dyn Fn(Result<(), String>)>) + 'static) -> gtk::Switch {
    let sw = gtk::Switch::builder().sensitive(false).build();
    let get = std::sync::Arc::new(get);
    let quiet = Rc::new(std::cell::Cell::new(false));
    let load: Rc<dyn Fn()> = Rc::new(glib::clone!(#[weak] sw, #[strong] quiet, move || {
        let get = get.clone();
        background(move || get(), glib::clone!(#[weak] sw, #[strong] quiet, move |r| {
            if let Ok(on) = r { quiet.set(true); sw.set_active(on); quiet.set(false); }
            sw.set_sensitive(r.is_ok());
        }));
    }));
    load();
    sw.connect_active_notify(move |sw| {
        if quiet.get() { return; }
        sw.set_sensitive(false);
        let load = load.clone();
        set(sw.is_active(), Rc::new(glib::clone!(#[weak] sw, move |r| { if let Err(e) = r { alert(window_of(&sw).as_ref(), "The setting was not changed", &e); } load(); })));
    });
    sw
}

pub fn command_switch(get: impl Fn() -> Result<bool, String> + Send + Sync + 'static, argv: impl Fn(bool) -> Vec<String> + 'static) -> gtk::Switch {
    live_switch(get, move |on, done| { let a = argv(on); background(move || breteus_ui::run(&a.iter().map(String::as_str).collect::<Vec<_>>()).map(drop), move |r| done(r)); })
}

pub fn slider(min: f64, max: f64, step: f64, value: f64, changed: impl Fn(&gtk::Scale, f64) + 'static) -> gtk::Scale {
    let s = gtk::Scale::with_range(gtk::Orientation::Horizontal, min, max, step);
    s.set_value(value);
    s.set_width_request(220);
    s.set_draw_value(true);
    s.set_value_pos(gtk::PositionType::Left);
    s.set_digits(if step < 0.1 { 2 } else if step < 1.0 { 1 } else { 0 });
    let changed = Rc::new(changed);
    let pending = Rc::new(std::cell::RefCell::new(None::<glib::SourceId>));
    s.connect_value_changed(move |s| {
        if let Some(id) = pending.take() { id.remove(); }
        let (changed, slot, s) = (changed.clone(), pending.clone(), s.clone());
        pending.replace(Some(glib::timeout_add_local_once(std::time::Duration::from_millis(150), move || { slot.take(); changed(&s, s.value()); })));
    });
    s
}

/// Drop-down over fixed choices.
pub fn choice<T: Clone + 'static>(options: &[(&str, T)], current: usize, changed: impl Fn(&gtk::DropDown, T) + 'static) -> gtk::DropDown {
    let d = gtk::DropDown::from_strings(&options.iter().map(|o| o.0).collect::<Vec<_>>());
    d.set_selected(current as u32);
    let values: HashMap<u32, T> = options.iter().enumerate().map(|(i, o)| (i as u32, o.1.clone())).collect();
    d.connect_selected_notify(move |d| if let Some(v) = values.get(&d.selected()) { changed(d, v.clone()); });
    d
}

/// Window that shows a daemon job's output and result.
pub fn job(near: &impl IsA<gtk::Widget>, title: &str, request: breteus_ipc::Request, done: impl FnOnce(bool) + 'static) {
    let bar = gtk::ProgressBar::builder().pulse_step(0.08).build();
    let line = ellipsized("Waiting for permission…", &["mono", "muted"]);
    let win = gtk::Window::builder().title(title).default_width(480).resizable(false).modal(true).build();
    win.set_transient_for(window_of(near).as_ref());
    let content = vbox!(12; label(title, &["title"]), bar, line);
    content.add_css_class("auth");
    win.set_child(Some(&content));
    win.present();
    glib::timeout_add_local(std::time::Duration::from_millis(80), glib::clone!(#[weak] bar, #[upgrade_or] glib::ControlFlow::Break, move || { bar.pulse(); glib::ControlFlow::Continue }));
    let (parent, title) = (window_of(near), title.to_string());
    daemon(request, move |l| line.set_text(&l), move |r| {
        win.destroy();
        match &r { Ok(_) => alert(parent.as_ref(), &format!("{title}: finished"), ""), Err(e) => alert(parent.as_ref(), &format!("{title}: not finished"), e) }
        done(r.is_ok());
    });
}
