//! Start menu and global search: one panel, pinned and installed apps when empty, ranked results when typing.
use crate::{overlay, search, Overlay};
use breteus_ui::{gtk, gtk::{gdk, gio, glib, prelude::*}, *};
use std::{cell::{Cell, RefCell}, path::PathBuf, rc::Rc, time::Instant};

const SETTINGS: [(&str, &str); 12] = [("Date time clock location country region zone", "time"), ("Personalization wallpaper accent colour theme", "personalization"), ("Network Wi-Fi internet DNS", "network"),
    ("Bluetooth devices", "bluetooth"), ("Sound volume microphone", "sound"), ("Displays resolution night light", "displays"), ("Input keyboard mouse touchpad", "input"),
    ("Security permissions updates", "security"), ("Firewall ports rules blocked", "firewall"), ("Users password", "users"), ("Apps default startup uninstall", "apps"), ("About drivers system version", "about")];

type Action = Rc<dyn Fn()>;
struct Item { icon: gtk::Image, title: String, detail: String, run: Action, app: Option<gio::AppInfo> }

pub struct Start { pub overlay: Overlay, entry: gtk::Entry, browse: gtk::Box, results: gtk::ListBox, stack: gtk::Stack, actions: RefCell<Vec<Action>>,
    files: Rc<RefCell<(Option<Instant>, Vec<PathBuf>)>>, stale: Rc<Cell<bool>>, nested: Cell<Option<std::time::SystemTime>> }

pub fn apps() -> Vec<gio::AppInfo> {
    let mut list: Vec<_> = gio::AppInfo::all().into_iter().filter(|a| a.should_show()).collect();
    list.sort_by_key(|a| a.display_name().to_lowercase());
    list
}
pub fn app_icon(app: &gio::AppInfo, size: i32) -> gtk::Image {
    let i = app.icon().map(|i| gtk::Image::from_gicon(&i)).unwrap_or_else(|| icon("apps", size));
    i.set_pixel_size(size);
    i
}
pub fn launch_app(app: &gio::AppInfo, files: &[gio::File]) {
    let context = gdk::Display::default().map(|d| d.app_launch_context());
    if let Err(e) = app.launch(files, context.as_ref()) { alert(None, &format!("{} could not start", app.display_name()), e.message()); }
}
pub fn open_path(path: &std::path::Path) {
    let file = gio::File::for_path(path);
    if path.is_dir() { return launch(&["breteus-files", &path.to_string_lossy()]); }
    if let Err(e) = gio::AppInfo::launch_default_for_uri(&file.uri(), gio::AppLaunchContext::NONE) { alert(None, "No app can open this file", e.message()); }
}

/// Newest change among the folders below the user's launchers. Wine puts its launchers there.
fn nested_change(dir: &std::path::Path) -> Option<std::time::SystemTime> {
    std::fs::read_dir(dir).ok()?.flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .flat_map(|e| [e.metadata().ok().and_then(|m| m.modified().ok()), nested_change(&e.path())]).flatten().max()
}
/// GIO watches only the top folder, and re-reads everything when something changes there.
fn notice_nested(seen: &Cell<Option<std::time::SystemTime>>) {
    let dir = glib::user_data_dir().join("applications");
    let now = nested_change(&dir);
    if seen.replace(now) == now { return; }
    let nudge = dir.join(".breteus-refresh");
    if std::fs::write(&nudge, "").is_ok() { let _ = std::fs::remove_file(nudge); }
}

impl Start {
    pub fn new(app: &gtk::Application) -> Rc<Self> {
        let entry = gtk::Entry::builder().placeholder_text("Search apps, files, settings, or type a sum").primary_icon_name(icon_name("search")).hexpand(true).build();
        entry.update_property(&[gtk::accessible::Property::Label("Search")]);
        let browse = vbox!(12;);
        let results = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::Browse).build();
        let stack = gtk::Stack::new();
        stack.add_named(&scrolled(&browse), Some("browse"));
        stack.add_named(&scrolled(&results), Some("results"));
        stack.set_size_request(-1, 420);

        let user = user_name();
        let admin = breteus_ui::run(&["id", "-nG"]).is_ok_and(|g| g.split_whitespace().any(|g| g == "sudo"));
        let host = std::fs::read_to_string("/etc/hostname").unwrap_or_default();
        let who = vbox!(0; label(&format!("{user}@{}", host.trim()), &["label"]), label(if admin { "Administrator" } else { "Standard user" }, &["mono", "muted"]));
        let footer = hbox!(8; avatar(&user, true), expand(who));
        let quick = |name: &str, text: &str, class: &str| gtk::Button::builder().child(&hbox!(4; icon(name, 15), label(text, &[]))).css_classes([class]).valign(gtk::Align::Center).build();
        let lock = quick("lock", "Lock", "plain");
        let power = quick("power_settings_new", "Power", "destructive");
        power.connect_clicked(glib::clone!(#[weak] app, move |_| app.activate_action("power", None)));
        if std::path::Path::new("/run/live/medium").exists() {
            let install = quick("install_desktop", "Install Breteus", "suggested");
            install.connect_clicked(|_| launch(&["breteus-installer"]));
            footer.append(&install);
        }
        footer.append(&lock);
        footer.append(&power);

        let head = hbox!(8; expand(label("Start", &["headline-md"])), label("ESC TO CLOSE", &["mono", "muted", "keycap"]));
        let panel = vbox!(16; head, entry, stack, gtk::Separator::new(gtk::Orientation::Horizontal), footer);
        panel.set_css_classes(&["panel", "low", "auth", "reveal"]);
        panel.set_size_request(768, -1);
        let overlay = overlay(app, "breteus-start", &panel, gtk::Align::Start);
        // Home is right behind the space beside the panel.
        crate::on_app(&overlay.window, None, |id| crate::move_pin(crate::Place::Home, id, None));
        let this = Rc::new(Self { overlay, entry, browse, results, stack, actions: RefCell::default(), files: Rc::default(), stale: Rc::new(Cell::new(true)), nested: Cell::default() });

        lock.connect_clicked(glib::clone!(#[weak(rename_to = o)] this.overlay.window, move |_| { o.set_visible(false); launch(&["breteus-greeter", "--lock"]); }));
        this.entry.connect_changed(glib::clone!(#[weak] this, move |_| this.update()));
        this.entry.connect_activate(glib::clone!(#[weak] this, move |_| if this.stack.visible_child_name().as_deref() == Some("results") {
            let row = this.results.selected_row().map_or(0, |r| r.index());
            this.activate(row as usize);
        }));
        this.results.connect_row_activated(glib::clone!(#[weak] this, move |_, r| this.activate(r.index() as usize)));
        on_key(&this.entry, glib::clone!(#[weak] this, #[upgrade_or] false, move |_, key, _| {
            let step = match key { gdk::Key::Down => 1, gdk::Key::Up => -1, _ => return false };
            let at = this.results.selected_row().map_or(0, |r| r.index() + step);
            if let Some(r) = this.results.row_at_index(at) { this.results.select_row(Some(&r)); }
            this.stack.visible_child_name().as_deref() == Some("results")
        }));
        // Fires for .deb, Flatpak and AppImage launchers and for Chrome web apps written to ~/.local/share/applications.
        let monitor = gio::AppInfoMonitor::get();
        monitor.connect_changed(glib::clone!(#[weak] this, move |_| { this.stale.set(true); if this.overlay.window.is_visible() { this.fill(); this.update(); } }));
        std::mem::forget(monitor);
        on_config(glib::clone!(#[weak] this, move |_| { this.stale.set(true); if this.overlay.window.is_visible() { this.fill(); } }));
        this
    }

    pub fn open(self: &Rc<Self>) {
        notice_nested(&self.nested);
        self.entry.set_text("");
        self.fill();
        self.update();
        self.overlay.window.present();
        self.entry.grab_focus();
        self.refresh_files();
    }

    fn refresh_files(self: &Rc<Self>) {
        if self.files.borrow().0.is_some_and(|t| t.elapsed().as_secs() < 60) { return; }
        self.files.borrow_mut().0 = Some(Instant::now());
        let this = self.clone();
        background(|| search::index(&glib::home_dir()), move |list| { this.files.borrow_mut().1 = list; this.update(); });
    }

    fn card(self: &Rc<Self>, app: &gio::AppInfo, big: bool) -> gtk::Button {
        let name = label(&crate::bars::cut(&app.display_name(), if big { 16 } else { 24 }), &[if big { "title" } else { "body-sm" }]);
        let child = if big { vbox!(4; { let i = app_icon(app, 24); i.set_halign(gtk::Align::Start); i }, name, ellipsized(&app.description().unwrap_or_default(), &["body-sm", "muted"])) }
            else { hbox!(8; app_icon(app, 20), name) };
        let b = gtk::Button::builder().child(&child).css_classes(if big { ["card"] } else { ["flat"] }).tooltip_text(app.display_name()).hexpand(true).build();
        b.connect_clicked(glib::clone!(#[strong] app, #[strong(rename_to = this)] self, move |_| { this.overlay.window.set_visible(false); launch_app(&app, &[]); }));
        crate::pin_menu(&b, app, glib::clone!(#[weak] b, move || b.emit_clicked()));
        crate::drag_app(&b, app);
        b
    }

    fn fill(self: &Rc<Self>) {
        let fresh_recent = recent_files(6);
        if !self.stale.replace(false) && self.browse.first_child().is_some() && fresh_recent.is_empty() { return; }
        clear_box(&self.browse);
        let all = apps();
        let grid = |cols: i32| gtk::Grid::builder().column_spacing(12).row_spacing(if cols == 4 { 12 } else { 4 }).column_homogeneous(true).build();
        let pinned = grid(4);
        let pins = config().start.pinned.clone();
        for (i, app) in pins.iter().filter_map(|id| all.iter().find(|a| a.id().is_some_and(|a| a == *id))).enumerate() {
            pinned.attach(&self.card(app, true), i as i32 % 4, i as i32 / 4, 1, 1);
        }
        self.browse.append(&pinned);
        self.browse.append(&label("ALL APPS", &["label", "muted"]));
        let list = grid(3);
        for (i, app) in all.iter().enumerate() { list.attach(&self.card(app, false), i as i32 % 3, i as i32 / 3, 1, 1); }
        self.browse.append(&list);
        if !fresh_recent.is_empty() {
            self.browse.append(&label("RECENT FILES", &["label", "muted"]));
            for path in fresh_recent {
                let b = gtk::Button::builder().child(&hbox!(8; icon("description", 18), ellipsized(&path.file_name().unwrap_or_default().to_string_lossy(), &["body-sm"]),
                    expand(ellipsized(&tilde(&path), &["mono", "muted"])))).css_classes(["flat"]).build();
                b.connect_clicked(glib::clone!(#[weak(rename_to = w)] self.overlay.window, move |_| { w.set_visible(false); open_path(&path); }));
                self.browse.append(&b);
            }
        }
    }

    fn update(self: &Rc<Self>) {
        let query = self.entry.text().trim().to_string();
        self.stack.set_visible_child_name(if query.is_empty() { "browse" } else { "results" });
        self.results.remove_all();
        let mut actions = self.actions.borrow_mut();
        actions.clear();
        if query.is_empty() { return; }
        for item in self.find(&query) {
            let row = hbox!(12; item.icon, label(&item.title, &[]), expand(ellipsized(&item.detail, &["mono", "muted"])));
            for m in [gtk::Widget::set_margin_top, gtk::Widget::set_margin_bottom, gtk::Widget::set_margin_start, gtk::Widget::set_margin_end] { m(row.upcast_ref(), 8); }
            if let Some(a) = &item.app { let run = item.run.clone(); let w = self.overlay.window.clone(); crate::pin_menu(&row, a, move || { w.set_visible(false); run(); }); }
            self.results.append(&row);
            actions.push(item.run);
        }
        self.results.select_row(self.results.row_at_index(0).as_ref());
    }

    fn find(&self, query: &str) -> Vec<Item> {
        let mut out = Vec::new();
        if let Some(v) = search::calculate(query) {
            let text = format!("{}", (v * 1e10).round() / 1e10);
            let copy = text.clone();
            out.push(Item { icon: icon("calculate", 20), title: format!("= {text}"), detail: "Copy result".into(),
                run: Rc::new(move || if let Some(d) = gdk::Display::default() { d.clipboard().set_text(&copy) }), app: None });
        }
        let mut ranked: Vec<(i32, Item)> = Vec::new();
        for app in apps() {
            let extra = app.downcast_ref::<gio_unix::DesktopAppInfo>().map(|d| d.keywords().join(" ")).unwrap_or_default();
            let best = search::score(query, &app.display_name()).max(search::score(query, &extra).filter(|_| query.len() > 2).map(|s| s / 2));
            if let Some(s) = best {
                let target = app.clone();
                ranked.push((s + 200, Item { icon: app_icon(&app, 20), title: app.display_name().into(), detail: app.description().unwrap_or_default().into(), run: Rc::new(move || launch_app(&target, &[])), app: Some(app.clone()) }));
            }
        }
        for (words, page) in SETTINGS {
            if let Some(s) = words.split(' ').filter_map(|w| search::score(query, w)).max().filter(|s| *s > 500) {
                ranked.push((s, Item { icon: icon("tune", 20), title: words.split(' ').next().unwrap_or(page).into(), detail: "Settings".into(), run: Rc::new(move || launch(&["breteus-settings", "--page", page])), app: None }));
            }
        }
        let mut files: Vec<(i32, &PathBuf)> = Vec::new();
        let cache = self.files.borrow();
        if query.chars().count() >= 2 {
            files = cache.1.iter().filter_map(|p| Some((search::score(query, &p.file_name()?.to_string_lossy()).filter(|s| *s > 500)?, p))).collect();
            files.sort_by_key(|f| -f.0);
        }
        for (s, p) in files.into_iter().take(12) {
            let path = p.clone();
            ranked.push((s - 100, Item { icon: icon(if p.is_dir() { "folder" } else { "description" }, 20), title: p.file_name().unwrap_or_default().to_string_lossy().into(), detail: tilde(p), run: Rc::new(move || open_path(&path)), app: None }));
        }
        ranked.sort_by_key(|r| -r.0);
        out.extend(ranked.into_iter().take(14).map(|r| r.1));
        let url = format!("https://www.google.com/search?q={}", glib::Uri::escape_string(query, None, false));
        out.push(Item { icon: icon("public", 20), title: format!("Search the web for “{query}”"), detail: "Google Chrome".into(), run: Rc::new(move || launch(&["google-chrome-stable", &url])), app: None });
        out
    }

    fn activate(&self, i: usize) {
        let action = self.actions.borrow().get(i).cloned();
        self.overlay.window.set_visible(false);
        if let Some(run) = action { run(); }
    }
}

pub fn recent_files(n: usize) -> Vec<PathBuf> {
    let mut items = gtk::RecentManager::default().items();
    items.sort_by_key(|i| std::cmp::Reverse(i.modified().to_unix()));
    items.iter().filter_map(|i| gio::File::for_uri(&i.uri()).path()).filter(|p| p.exists()).take(n).collect()
}
pub fn tilde(path: &std::path::Path) -> String {
    match path.strip_prefix(glib::home_dir()) { Ok(rest) => format!("~/{}", rest.display()), Err(_) => path.display().to_string() }
}
