//! Desktop shell: wallpaper and home cards, system bar, taskbar, Start menu, control center, notifications.
mod bars;
mod center;
mod home;
mod night;
mod notify;
mod power;
mod run;
mod search;
mod spaces;
mod start;
mod system;
mod windows;

use breteus_config::Config;
use breteus_ui::{gtk, gtk::{gdk, gio, glib, prelude::*}, *};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use std::{cell::RefCell, collections::HashMap, rc::Rc};

/// Full-screen transparent window holding one panel; Escape or a click outside the panel closes it.
pub struct Overlay { pub window: gtk::Window }

pub fn overlay(app: &gtk::Application, name: &str, panel: &impl IsA<gtk::Widget>, side: gtk::Align) -> Overlay {
    let window = gtk::Window::builder().application(app).css_classes(["clear"]).build();
    window.init_layer_shell();
    window.set_layer(Layer::Top);
    window.set_namespace(Some(name));
    window.set_keyboard_mode(KeyboardMode::Exclusive);
    for e in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] { window.set_anchor(e, true); }
    let panel = panel.as_ref();
    for m in [gtk::Widget::set_margin_top, gtk::Widget::set_margin_bottom, gtk::Widget::set_margin_start, gtk::Widget::set_margin_end] { m(panel, 16); }
    let area = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    if side != gtk::Align::End { area.add_css_class("scrim"); }
    area.append(panel);
    window.set_child(Some(&area));
    let weak = panel.downgrade();
    on_config(move |c| if let Some(p) = weak.upgrade() {
        use breteus_config::Position::*;
        let pos = c.taskbar.position;
        p.set_halign(if side == gtk::Align::Start && pos == Right { gtk::Align::End } else { side });
        p.set_hexpand(true);
        p.set_valign(if pos == Bottom || side == gtk::Align::Center && pos != Top { gtk::Align::End } else { gtk::Align::Start });
    });
    let click = gtk::GestureClick::new();
    click.connect_pressed(glib::clone!(#[weak] window, #[weak] area, move |_, _, x, y| if area.pick(x, y, gtk::PickFlags::DEFAULT).as_ref() == Some(area.upcast_ref()) { window.set_visible(false); }));
    area.add_controller(click);
    on_key(&window, |w, key, _| if key == gdk::Key::Escape { w.set_visible(false); true } else { false });
    Overlay { window }
}

/// Where an app can be pinned.
#[derive(Clone, Copy)]
pub enum Place { Home, Taskbar, Start }

impl Place {
    fn list(self, c: &mut Config) -> &mut Vec<String> { match self { Self::Home => &mut c.home.pinned, Self::Taskbar => &mut c.taskbar.pinned, Self::Start => &mut c.start.pinned } }
}

/// The menu entries that pin an app to each place, or remove it from there.
pub fn pin_entries(id: &str) -> [(&'static str, Place); 3] {
    let c = config();
    let on = |list: &[String]| list.iter().any(|x| x == id);
    [(if on(&c.home.pinned) { "Unpin from Home" } else { "Pin to Home" }, Place::Home), (if on(&c.taskbar.pinned) { "Unpin from taskbar" } else { "Pin to taskbar" }, Place::Taskbar),
        (if on(&c.start.pinned) { "Unpin from Start" } else { "Pin to Start" }, Place::Start)]
}

pub fn toggle_pin(place: Place, id: &str) {
    if let Err(e) = Config::update(|c| { let p = place.list(c); if let Some(i) = p.iter().position(|x| x == id) { p.remove(i); } else { p.push(id.into()); } }) {
        alert(None, "Could not save the pinned apps", &e.to_string());
    }
    reload_config();
}

/// Put an app before another one, or at the end. It is pinned if it was not yet.
fn reorder(list: &mut Vec<String>, id: &str, before: Option<&str>) {
    if before == Some(id) { return; }
    list.retain(|x| x != id);
    let at = before.and_then(|b| list.iter().position(|x| x == b)).unwrap_or(list.len());
    list.insert(at, id.into());
}
pub fn move_pin(place: Place, id: &str, before: Option<&str>) {
    if let Err(e) = Config::update(|c| reorder(place.list(c), id, before)) { alert(None, "Could not save the pinned apps", &e.to_string()); }
    // Not within the drop itself: this rebuilds the widget that the app was dropped on.
    glib::idle_add_local_once(reload_config);
}

/// Let an app be dragged to Home, the taskbar or Start. What travels is its desktop file id.
pub fn drag_app(widget: &impl IsA<gtk::Widget>, app: &gio::AppInfo) {
    let (id, app) = (app.id().unwrap_or_default().to_string(), app.clone());
    let source = gtk::DragSource::builder().actions(gdk::DragAction::MOVE).propagation_phase(gtk::PropagationPhase::Capture).build();
    source.connect_prepare(move |s, _, _| {
        let icon = start::app_icon(&app, 40);
        s.set_icon(Some(&gtk::IconTheme::for_display(&icon.display()).lookup_by_gicon(&icon.gicon().unwrap_or_else(|| gio::ThemedIcon::new(&icon_name("apps")).upcast()), 40, 1, gtk::TextDirection::None, gtk::IconLookupFlags::empty())), 20, 20);
        Some(gdk::ContentProvider::for_value(&id.to_value()))
    });
    widget.add_controller(source);
}

/// Take an installed app that is dragged here; and files, if this stands for an app, which then opens them.
/// One target for both, as files also travel as text and would end up at a second one.
pub fn on_app(widget: &impl IsA<gtk::Widget>, opens: Option<&gio::AppInfo>, run: impl Fn(&str) + 'static) {
    let target = gtk::DropTarget::new(glib::Type::INVALID, gdk::DragAction::MOVE | gdk::DragAction::COPY);
    target.set_types(&[gdk::FileList::static_type(), String::static_type()]);
    let opens = opens.filter(|a| a.supports_files() || a.supports_uris()).cloned();
    target.connect_drop(move |_, value, _, _| {
        if let Ok(files) = value.get::<gdk::FileList>() {
            if let Some(app) = &opens { start::launch_app(app, &files.files()); }
            return opens.is_some();
        }
        // Any text can be dropped, so everything but the id of an app is refused.
        let Some(id) = value.get::<String>().ok().filter(|id| start::apps().iter().any(|a| a.id().is_some_and(|a| a == *id))) else { return false };
        run(&id);
        true
    });
    widget.add_controller(target);
}

type Entries = Vec<(&'static str, Box<dyn Fn()>)>;
/// Menu at a point in a widget, or at the widget itself.
pub fn popup(widget: &impl IsA<gtk::Widget>, at: Option<(f64, f64)>, entries: Entries) {
    let list = vbox!(0;);
    let pop = gtk::Popover::builder().child(&list).has_arrow(at.is_none()).build();
    pop.set_parent(widget);
    if let Some((x, y)) = at { pop.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1))); pop.set_halign(gtk::Align::Start); }
    pop.connect_closed(|p| { let p = p.clone(); glib::idle_add_local_once(move || p.unparent()); });
    for (text, run) in entries {
        let b = gtk::Button::builder().child(&label(text, &[])).css_classes(["flat"]).build();
        // The widget under the menu may be rebuilt by this, so let the menu close first.
        let run = Rc::new(run);
        b.connect_clicked(glib::clone!(#[weak] pop, move |_| { pop.popdown(); let run = run.clone(); glib::idle_add_local_once(move || run()); }));
        list.append(&b);
    }
    pop.popup();
}

/// Right-click menu for anything that stands for an app.
pub fn pin_menu(widget: &impl IsA<gtk::Widget>, app: &gio::AppInfo, open: impl Fn() + 'static) {
    let Some(id) = app.id().map(|i| i.to_string()) else { return };
    let (widget, open) = (widget.as_ref(), Rc::new(open));
    let click = gtk::GestureClick::builder().button(3).build();
    click.connect_pressed(glib::clone!(#[weak] widget, move |_, _, _, _| {
        let open = open.clone();
        let mut entries: Entries = vec![("Open", Box::new(move || open()))];
        for (text, place) in pin_entries(&id) { let id = id.clone(); entries.push((text, Box::new(move || toggle_pin(place, &id)))); }
        popup(&widget, None, entries);
    }));
    widget.add_controller(click);
}

pub struct Shell {
    pub app: gtk::Application,
    links: gtk::Window,
    pub power: Rc<power::Power>,
    pub spaces: Rc<spaces::Spaces>,
    pub keys: RefCell<Option<windows::Keys>>,
    pub start: Rc<start::Start>,
    pub center: Rc<center::Center>,
    pub notes: Rc<notify::Notifier>,
    pub windows: Rc<RefCell<Vec<windows::Window>>>,
    pub workspaces: RefCell<Vec<windows::Workspace>>,
    screens: RefCell<HashMap<gdk::Monitor, bars::Screen>>,
}

impl Shell {
    /// Pointer-toggled panels: opening one closes the others.
    pub fn toggle(self: &Rc<Self>, panel: &str) {
        let windows = [("start", &self.start.overlay.window), ("control-center", &self.center.quick.window), ("notifications", &self.center.day.window), ("quick-links", &self.links), ("power", &self.power.overlay.window), ("workspaces", &self.spaces.overlay.window)];
        for (name, w) in windows {
            if name != panel || w.is_visible() { w.set_visible(false); continue; }
            match name { "start" => self.start.open(), "control-center" => self.center.open_quick(), "quick-links" => self.links.present(), "power" => self.power.open(self), "workspaces" => self.spaces.open(self), _ => self.center.open_day() }
        }
    }

    fn sync_screens(self: &Rc<Self>) {
        let now = monitors();
        let mut screens = self.screens.borrow_mut();
        screens.retain(|m, s| { let keep = now.contains(m); if !keep { s.close(); } keep });
        for m in now { screens.entry(m.clone()).or_insert_with(|| bars::Screen::new(self, &m)); }
    }
    fn refresh_bars(&self) { for s in self.screens.borrow().values() { s.refresh(self); } }

    /// Super+D: hide every window, or bring them back when all are hidden.
    pub fn show_desktop(&self) {
        let windows = self.windows.borrow();
        let hide = windows.iter().any(|w| !w.minimized);
        for w in windows.iter() { if hide { w.minimize() } else { w.restore() } }
    }
}

fn main() -> glib::ExitCode {
    let app = application("org.breteus.Shell", gio::ApplicationFlags::FLAGS_NONE);
    app.connect_activate(|app| {
        if !app.windows().is_empty() { return; }
        std::mem::forget(app.hold());
        build(app);
    });
    app.run()
}

/// Super+X, or a right click on Start. A window of its own, as a menu opened by a key gets no keyboard.
fn quick_links(app: &gtk::Application) -> gtk::Window {
    let list = vbox!(0;);
    list.set_css_classes(&["panel", "low"]);
    let window = overlay(app, "breteus-quick-links", &list, gtk::Align::Start).window;
    if let Some(area) = window.child() { area.remove_css_class("scrim"); }
    let act = |a: &'static str| -> Box<dyn Fn()> { let app = app.clone(); Box::new(move || app.activate_action(a, None)) };
    let run = |argv: &'static [&'static str]| -> Box<dyn Fn()> { Box::new(move || launch(argv)) };
    let entries: Entries = vec![("Apps", run(&["breteus-settings", "--page", "apps"])), ("Displays", run(&["breteus-settings", "--page", "displays"])), ("Network", run(&["breteus-settings", "--page", "network"])),
        ("Bluetooth", run(&["breteus-settings", "--page", "bluetooth"])), ("Drives", run(&["breteus-files", "computer:///"])), ("Terminal", run(&["breteus-terminal"])), ("Task Manager", run(&["breteus-taskmgr"])),
        ("Settings", run(&["breteus-settings"])), ("Files", run(&["breteus-files"])), ("Search", act("search")), ("Run…", act("run")), ("Lock", run(&["breteus-greeter", "--lock"])),
        ("Shut down, sleep or switch user…", act("power")), ("Show desktop", act("show-desktop"))];
    for (text, open) in entries {
        let b = gtk::Button::builder().child(&label(text, &[])).css_classes(["flat"]).build();
        b.connect_clicked(glib::clone!(#[weak] window, move |_| { window.set_visible(false); open(); }));
        list.append(&b);
    }
    window
}

fn build(app: &gtk::Application) {
    let notes = notify::Notifier::new(app);
    let shell = Rc::new(Shell { app: app.clone(), links: quick_links(app), power: power::Power::new(app), spaces: spaces::Spaces::new(app), keys: RefCell::default(), start: start::Start::new(app), center: center::Center::new(app, &notes), notes,
        windows: Rc::default(), workspaces: RefCell::default(), screens: RefCell::default() });
    system::apply_settings();

    let action = |name: &str, f: Box<dyn Fn()>| { let a = gio::SimpleAction::new(name, None); a.connect_activate(move |_, _| f()); app.add_action(&a); };
    for name in ["start", "control-center", "notifications", "quick-links", "workspaces"] { let s = shell.clone(); action(name, Box::new(move || s.toggle(name))); }
    let s = shell.clone();
    action("search", Box::new(move || s.toggle("start")));
    action("run", Box::new(run::open));
    power::action(&shell, app);
    spaces::actions(&shell, app);
    let s = shell.clone();
    action("show-desktop", Box::new(move || s.show_desktop()));
    for (name, minimize) in [("minimize-all", true), ("restore-all", false)] {
        let s = shell.clone();
        action(name, Box::new(move || for w in s.windows.borrow().iter() { if minimize { w.minimize() } else { w.restore() } }));
    }
    // Super+1 to 9: the taskbar's first to ninth app.
    let nth = gio::SimpleAction::new("task", Some(glib::VariantTy::INT32));
    nth.connect_activate(glib::clone!(#[strong] shell, move |_, n| if let (Some(n), Some(screen)) = (n.and_then(|n| n.get::<i32>()), shell.screens.borrow().values().next()) { screen.press(n); }));
    app.add_action(&nth);
    shell.sync_screens();
    let list = gdk::Display::default().expect("no display").monitors();
    list.connect_items_changed(glib::clone!(#[strong] shell, move |_, _, _, _| shell.sync_screens()));
    std::mem::forget(list);

    let (tx, rx) = async_channel::unbounded();
    std::thread::spawn(move || if let Err(e) = windows::watch(tx) { eprintln!("window list: {e}"); });
    glib::spawn_future_local(glib::clone!(#[strong] shell, async move {
        while let Ok(event) = rx.recv().await {
            match event { windows::Event::Windows(w) => { hold_video(w.iter().any(|w| w.large && !w.minimized)); shell.windows.replace(w); } windows::Event::Workspaces(w) => { shell.workspaces.replace(w); if shell.spaces.overlay.window.is_visible() { shell.spaces.fill(&shell); } }
                windows::Event::Keys(k) => { shell.keys.replace(Some(k)); } }
            shell.refresh_bars();
        }
    }));
    on_config(glib::clone!(#[weak] shell, move |_| shell.refresh_bars()));
    automount(&shell);
}

/// Mount removable drives as they are plugged in and say so.
fn automount(shell: &Rc<Shell>) {
    let monitor = gio::VolumeMonitor::get();
    let mount = |v: &gio::Volume| if v.should_automount() && v.get_mount().is_none() {
        let name = v.name();
        v.mount(gio::MountMountFlags::NONE, gio::MountOperation::NONE, gio::Cancellable::NONE, move |r| if let Err(e) = r { eprintln!("mount {name}: {e}") });
    };
    for v in monitor.volumes() { mount(&v); }
    monitor.connect_volume_added(move |_, v| mount(v));
    monitor.connect_mount_added(glib::clone!(#[weak] shell, move |_, m| if let Some(path) = m.root().path() {
        shell.notes.post(&format!("{} connected", m.name()), "Select to open it in Files.", move || launch(&["breteus-files", &path.to_string_lossy()]));
    }));
    std::mem::forget(monitor);
}

#[cfg(test)]
mod tests {
    #[test]
    fn pins_move() {
        let after = |id: &str, before: Option<&str>| { let mut l: Vec<String> = ["a", "b", "c"].map(String::from).into(); super::reorder(&mut l, id, before); l.concat() };
        assert_eq!(after("c", Some("a")), "cab");
        assert_eq!(after("a", Some("c")), "bac");
        assert_eq!(after("a", None), "bca");
        assert_eq!(after("x", Some("b")), "axbc");
        assert_eq!(after("b", Some("b")), "abc");
    }
}
