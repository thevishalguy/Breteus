//! Per-monitor surfaces: background, system bar and taskbar.
use crate::{Shell, home, spaces, start, system, windows::Window};
use breteus_config::Position;
use breteus_ui::{gtk, gtk::{gdk, gio, glib, prelude::*}, *};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use std::{cell::RefCell, rc::Rc};

pub struct Screen { background: gtk::Window, top: gtk::Window, bar: gtk::Window, tasks: gtk::Box, spaces: gtk::Button, start: gtk::Button, desk: gtk::Label, shown: RefCell<String> }

fn layer(shell: &Shell, monitor: &gdk::Monitor, name: &str, layer: Layer) -> gtk::Window {
    let w = gtk::Window::builder().application(&shell.app).css_classes(["clear"]).build();
    w.init_layer_shell();
    w.set_layer(layer);
    w.set_monitor(Some(monitor));
    w.set_namespace(Some(name));
    w
}

impl Screen {
    pub fn new(shell: &Rc<Shell>, monitor: &gdk::Monitor) -> Self {
        let background = layer(shell, monitor, "breteus-background", Layer::Background);
        for e in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] { background.set_anchor(e, true); }
        background.set_exclusive_zone(-1);
        background.set_keyboard_mode(KeyboardMode::OnDemand);
        let paper = wallpaper(Some(monitor), None);
        paper.add_overlay(&home::home());
        background.set_child(Some(&paper));

        let top = layer(shell, monitor, "breteus-sysbar", Layer::Top);
        for e in [Edge::Top, Edge::Left, Edge::Right] { top.set_anchor(e, true); }
        top.auto_exclusive_zone_enable();
        let square = gtk::Box::builder().css_classes(["square"]).valign(gtk::Align::Center).build();
        let desk = label("", &["mono"]);
        let status = hbox!(16;);
        // The user, the workspace, the network and the battery; nothing else belongs here.
        let strip = gtk::CenterBox::builder().start_widget(&hbox!(8; square, label(&user_name(), &["mono"]), spaces::opener(shell, &desk))).end_widget(&status).css_classes(["sysbar"]).build();
        top.set_child(Some(&strip));

        let bar = layer(shell, monitor, "breteus-taskbar", Layer::Top);
        let start = gtk::Button::builder().css_classes(["start"]).valign(gtk::Align::Center).tooltip_text("Start (Super)").build();
        start.connect_clicked(glib::clone!(#[weak] shell, move |_| shell.toggle("start")));
        shell.start.overlay.window.connect_visible_notify(glib::clone!(#[weak] start, move |w| if w.is_visible() { start.add_css_class("open") } else { start.remove_css_class("open") }));
        let (tasks, spaces) = (hbox!(4;), spaces::opener(shell, &icon("workspaces", 18)));
        let screen = Self { background, top, bar, tasks, spaces, start, desk, shown: RefCell::default() };
        screen.layout(shell, &status);
        screen.refresh(shell);
        for w in [&screen.background, &screen.top, &screen.bar] { w.present(); }
        screen
    }

    pub fn close(&self) { for w in [&self.background, &self.top, &self.bar] { w.destroy(); } }

    /// Arrange the taskbar for its position and keep clock, network and battery current.
    fn layout(&self, shell: &Rc<Shell>, status: &gtk::Box) {
        let volume = icon("volume_up", 16);
        let net = icon("lan", 16);
        let bell = icon("notifications", 16);
        let small = label("", &["mono"]);
        let tray = |child: &gtk::Widget, tip: &str| { let b = gtk::Button::builder().child(child).css_classes(["tray"]).tooltip_text(tip).valign(gtk::Align::Center).build(); b.update_property(&[gtk::accessible::Property::Label(tip)]); b };
        let audio = tray(volume.upcast_ref(), "Sound (scroll to change, click to mute)");
        let quick = tray(net.upcast_ref(), "Control center (Super+A)");
        let notes = tray(bell.upcast_ref(), "Notifications");
        let day = tray(small.upcast_ref(), "Calendar and notifications");
        quick.connect_clicked(glib::clone!(#[weak] shell, move |_| shell.toggle("control-center")));
        for b in [&notes, &day] { b.connect_clicked(glib::clone!(#[weak] shell, move |_| shell.toggle("notifications"))); }
        let accent = |w: &gtk::Image, on: bool| w.set_css_classes(if on { &["accent-text"] } else { &[] });
        shell.notes.on_change(glib::clone!(#[weak] bell, move |n| accent(&bell, n > 0)));
        on_config(glib::clone!(#[weak] bell, move |c| bell.set_icon_name(Some(&icon_name(if c.session.do_not_disturb { "notifications_off" } else { "notifications" })))));

        let show_volume = Rc::new(glib::clone!(#[weak] volume, move || background(system::volume, glib::clone!(#[weak] volume, move |v| {
            volume.set_icon_name(Some(&icon_name(if v.is_none_or(|(level, muted)| muted || level == 0.0) { "volume_off" } else { "volume_up" })));
        }))));
        show_volume();
        // PipeWire comes up in parallel with the shell.
        glib::timeout_add_seconds_local_once(4, glib::clone!(#[strong] show_volume, move || show_volume()));
        let set = move |args: &'static [&'static str]| { let show = show_volume.clone(); background(move || breteus_ui::run(args), move |r| { if let Err(e) = r { eprintln!("{e}"); } show() }); };
        audio.connect_clicked(glib::clone!(#[strong] set, move |_| set(&["wpctl", "set-mute", "@DEFAULT_AUDIO_SINK@", "toggle"])));
        let wheel = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::VERTICAL | gtk::EventControllerScrollFlags::DISCRETE);
        wheel.connect_scroll(move |_, _, dy| {
            set(if dy < 0.0 { &["wpctl", "set-volume", "-l", "1", "@DEFAULT_AUDIO_SINK@", "5%+"] } else { &["wpctl", "set-volume", "@DEFAULT_AUDIO_SINK@", "5%-"] });
            glib::Propagation::Stop
        });
        audio.add_controller(wheel);

        let tick = glib::clone!(#[weak] small, #[upgrade_or] glib::ControlFlow::Break, move || {
            if let Ok(now) = glib::DateTime::now_local() {
                small.set_text(&now.format(if system::vertical(config().taskbar.position) { "%H:%M" } else { "%H:%M · %m/%d" }).unwrap_or_default());
            }
            glib::ControlFlow::Continue
        });
        tick();
        glib::timeout_add_seconds_local(1, tick);

        let poll = Rc::new(glib::clone!(#[weak] status, #[weak] net, move || background(|| (system::network(), system::battery()), glib::clone!(#[weak] status, #[weak] net, move |(n, battery): (system::Network, Option<system::Battery>)| {
            clear_box(&status);
            let online = !n.name.is_empty();
            let name = if !online { "wifi_off" } else if n.kind == "wifi" { "wifi" } else { "lan" };
            net.set_icon_name(Some(&icon_name(name)));
            net.set_css_classes(if online { &["success-text"] } else { &[] });
            let i = icon(name, 15);
            if online { i.add_css_class("success-text"); }
            status.append(&hbox!(4; i, label(if online { &n.name } else { "Offline" }, &["mono", "muted"])));
            if let Some(b) = battery {
                let i = icon(if b.charging { "battery_charging_90" } else { "battery_full" }, 15);
                i.add_css_class(if b.percent <= 15 && !b.charging { "error-text" } else { "accent-text" });
                status.append(&hbox!(4; i, label(&format!("{}%", b.percent), &["mono"])));
            }
        }))));
        poll();
        gio::NetworkMonitor::default().connect_network_changed(glib::clone!(#[strong] poll, move |_, _| poll()));
        // The network reports its changes itself; only a battery has to be asked.
        if system::battery().is_some() { glib::timeout_add_seconds_local(30, glib::clone!(#[weak] status, #[upgrade_or] glib::ControlFlow::Break, move || { let _ = status; poll(); glib::ControlFlow::Continue })); }

        let desktop = gtk::Button::builder().css_classes(["tray", "desktop"]).tooltip_text("Show desktop (Super+D)").build();
        desktop.update_property(&[gtk::accessible::Property::Label("Show desktop")]);
        desktop.connect_clicked(glib::clone!(#[weak] shell, move |_| shell.show_desktop()));
        let search = gtk::Button::builder().css_classes(["search"]).valign(gtk::Align::Center).tooltip_text("Search (Super+Space)").build();
        search.connect_clicked(glib::clone!(#[weak] shell, move |_| shell.toggle("start")));
        let menu = gtk::GestureClick::builder().button(3).build();
        menu.connect_pressed(glib::clone!(#[weak] shell, move |_, _, _, _| shell.toggle("quick-links")));
        self.start.add_controller(menu);

        // Dropped between or behind the icons.
        crate::on_app(&self.tasks, None, |id| crate::move_pin(crate::Place::Taskbar, id, None));
        let blank = gtk::GestureClick::builder().button(3).build();
        blank.connect_pressed(glib::clone!(#[weak(rename_to = tasks)] self.tasks, move |_, _, x, y| crate::popup(&tasks, Some((x, y)), vec![("Task Manager", Box::new(|| launch(&["breteus-taskmgr"]))),
            ("Taskbar settings", Box::new(|| launch(&["breteus-settings", "--page", "personalization"])))])));
        self.tasks.add_controller(blank);

        let (bar, start, tasks, spaces) = (self.bar.clone(), self.start.clone(), self.tasks.clone(), self.spaces.clone());
        let hover = gtk::EventControllerMotion::new();
        bar.add_controller(hover.clone());
        let edge_of = |p| match p { Position::Bottom => Edge::Bottom, Position::Top => Edge::Top, Position::Left => Edge::Left, Position::Right => Edge::Right };
        let slide = Rc::new(glib::clone!(#[weak] bar, move |hide: bool| {
            let t = &config().taskbar;
            let size = if system::vertical(t.position) { bar.width() } else { bar.height() };
            // Two pixels stay on screen to catch the pointer.
            bar.set_margin(edge_of(t.position), if t.autohide && hide { 2 - size.max(48) } else { 0 });
        }));
        hover.connect_enter(glib::clone!(#[strong] slide, move |_, _, _| slide(false)));
        hover.connect_leave(glib::clone!(#[strong] slide, move |_| slide(true)));
        // Many open apps scroll here instead of pushing the clock off the screen.
        // shortcut: scrolls with a touchpad or Shift+wheel only, add arrows if people miss them.
        let strip = gtk::ScrolledWindow::builder().child(&tasks).hscrollbar_policy(gtk::PolicyType::External).vscrollbar_policy(gtk::PolicyType::External)
            .propagate_natural_width(true).propagate_natural_height(true).build();
        on_config(move |c| {
            let p = c.taskbar.position;
            let vertical = system::vertical(p);
            for e in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] { bar.set_margin(e, 0); }
            bar.set_anchor(Edge::Top, vertical || p == Position::Top);
            bar.set_anchor(Edge::Bottom, vertical || p == Position::Bottom);
            bar.set_anchor(Edge::Left, !vertical || p == Position::Left);
            bar.set_anchor(Edge::Right, !vertical || p == Position::Right);
            let axis = if vertical { gtk::Orientation::Vertical } else { gtk::Orientation::Horizontal };
            tasks.set_orientation(axis);
            let square = gtk::Box::builder().css_classes(["square"]).valign(gtk::Align::Center).halign(gtk::Align::Center).build();
            start.set_child(Some(&if vertical { hbox!(0; square) } else { hbox!(8; square, label("Start", &[])) }));
            let glass = icon("search", 16);
            glass.add_css_class("accent-text");
            if vertical { search.set_css_classes(&["tray"]); search.set_child(Some(&glass)); }
            else { search.set_css_classes(&["search"]); search.set_child(Some(&hbox!(8; glass, label("Search apps, files, settings", &[])))); }
            strip.set_hexpand(!vertical);
            strip.set_vexpand(vertical);
            let tray = gtk::Box::new(axis, 0);
            let row = gtk::Box::new(axis, 12);
            for w in [audio.upcast_ref::<gtk::Widget>(), quick.upcast_ref(), notes.upcast_ref(), day.upcast_ref(), desktop.upcast_ref()] { if w.parent().is_some() { w.unparent(); } tray.append(w); }
            for w in [start.upcast_ref::<gtk::Widget>(), search.upcast_ref(), gtk::Separator::new(if vertical { gtk::Orientation::Horizontal } else { gtk::Orientation::Vertical }).upcast_ref(),
                strip.upcast_ref(), spaces.upcast_ref(), tray.upcast_ref()] {
                if let Some(old) = w.parent().and_downcast::<gtk::Box>() { old.remove(w); }
                row.append(w);
            }
            row.set_css_classes(&["taskbar", match p { Position::Bottom => "bottom", Position::Top => "top", Position::Left => "left", Position::Right => "right" }]);
            bar.set_child(Some(&row));
            if c.taskbar.autohide { bar.set_exclusive_zone(0); let s = slide.clone(); glib::idle_add_local_once(move || s(true)); } else { bar.auto_exclusive_zone_enable(); }
        });
    }

    /// Click the nth app of the taskbar, counted from 1.
    pub fn press(&self, n: i32) {
        let mut at = self.tasks.first_child();
        for _ in 1..n { at = at.and_then(|w| w.next_sibling()); }
        if let Some(b) = at.and_downcast::<gtk::Button>() { b.emit_clicked(); }
    }

    pub fn refresh(&self, shell: &Shell) {
        let windows = shell.windows.borrow();
        let spaces = shell.workspaces.borrow();
        let number = spaces.iter().position(|w| w.active).map_or(1, |i| i + 1);
        self.desk.set_text(&format!("Workspace {number}"));

        let c = config();
        // Titles change constantly in terminals and browsers; rebuild only when a button would look different.
        let key = format!("{:?}{:?}", windows.iter().map(|w| (&w.app_id, w.active, w.minimized)).collect::<Vec<_>>(), c.taskbar);
        if *self.shown.borrow() == key { return; }
        self.shown.replace(key);
        let vertical = system::vertical(c.taskbar.position);

        clear_box(&self.tasks);
        let apps = start::apps();
        let find = |id: &str| apps.iter().find(|a| a.id().is_some_and(|x| x == id));
        let mut groups: Vec<(String, Option<gio::AppInfo>, Vec<Window>)> = c.taskbar.pinned.iter().filter_map(|id| Some((id.clone(), Some(find(id)?.clone()), Vec::new()))).collect();
        for w in windows.iter() {
            let app = app_for(&w.app_id, &apps);
            // Some dialogs, such as Chromium's first-run ones, carry no app id.
            let id = app.as_ref().and_then(|a| a.id()).map_or_else(|| if w.app_id.is_empty() { w.title.clone() } else { w.app_id.clone() }, |i| i.to_string());
            match groups.iter_mut().find(|g| g.0 == id) { Some(g) => g.2.push(w.clone()), None => groups.push((id, app, vec![w.clone()])) }
        }
        let crowded = groups.iter().filter(|g| !g.2.is_empty()).count() > 1;
        // The rest of the bar takes 680 px and every icon 52; the name gets what is left, about 8 px a letter.
        let width = self.tasks.root().map_or(0, |r| r.width()).max(1280);
        let letters = ((width - 680 - 52 * groups.len() as i32 - 14) / 8).clamp(0, 16) as usize;
        for (id, app, open) in groups {
            let named = !vertical && letters > 3 && open.iter().any(|w| w.active || !crowded);
            self.tasks.append(&task(&id, app, open, if named { letters } else { 0 }, &shell.windows));
        }
    }
}

fn app_for(app_id: &str, apps: &[gio::AppInfo]) -> Option<gio::AppInfo> {
    let want = app_id.to_lowercase();
    let class = |a: &gio::AppInfo| a.downcast_ref::<gio_unix::DesktopAppInfo>().and_then(|d| d.startup_wm_class()).map(|c| c.to_lowercase());
    apps.iter().find(|a| a.id().is_some_and(|i| i.trim_end_matches(".desktop").to_lowercase() == want)).or_else(|| apps.iter().find(|a| class(a).as_ref() == Some(&want))).cloned()
}

/// By hand, because GTK also ellipsizes short letter-spaced labels that do fit.
pub fn cut(text: &str, max: usize) -> String {
    if text.chars().count() > max { text.chars().take(max - 1).chain(['…']).collect() } else { text.to_string() }
}

fn task(id: &str, app: Option<gio::AppInfo>, open: Vec<Window>, letters: usize, all: &Rc<RefCell<Vec<Window>>>) -> gtk::Button {
    let name = app.as_ref().map(|a| a.display_name().to_string()).or_else(|| open.first().map(|w| w.title.clone())).unwrap_or_else(|| id.to_string());
    let image = app.as_ref().map_or_else(|| icon("apps", 22), |a| start::app_icon(a, 22));
    let mut classes = vec!["task"];
    if !open.is_empty() { classes.push("running"); }
    if open.iter().any(|w| w.active) { classes.push("active"); image.add_css_class("accent-text"); }
    let child = if letters > 0 { hbox!(6; image, label(&cut(&name, letters), &[])) } else { hbox!(0; image) };
    let b = gtk::Button::builder().child(&child).css_classes(classes).has_tooltip(true).valign(gtk::Align::Center).build();
    b.update_property(&[gtk::accessible::Property::Label(&if open.len() > 1 { format!("{name} ({} windows)", open.len()) } else { name.clone() })]);
    // Pointing at an app lists its windows. Titles change without a new button, so they are looked up then.
    b.connect_query_tooltip(glib::clone!(#[strong] name, #[strong] open, #[strong] all, move |_, _, _, _, tip| {
        let text = all.borrow().iter().filter(|w| open.iter().any(|o| o.same(w))).fold(name.clone(), |t, w| format!("{t}\n• {}", cut(&w.title, 60)));
        tip.set_text(Some(&text));
        true
    }));

    if let Some(a) = &app {
        crate::drag_app(&b, a);
        let middle = gtk::GestureClick::builder().button(2).build();
        middle.connect_pressed(glib::clone!(#[strong] a, move |_, _, _, _| start::launch_app(&a, &[])));
        b.add_controller(middle);
    }
    let before = id.to_string();
    crate::on_app(&b, app.as_ref(), move |id| crate::move_pin(crate::Place::Taskbar, id, Some(&before)));
    if let Some(w) = open.first().cloned() {
        // Holding a dragged file over an app brings its window to the front.
        let over = gtk::DropControllerMotion::new();
        over.connect_enter(move |c, _, _| { let (c, w) = (c.clone(), w.clone()); glib::timeout_add_local_once(std::time::Duration::from_millis(600), move || if c.contains_pointer() { w.activate(); }); });
        b.add_controller(over);
    }

    b.connect_clicked(glib::clone!(#[strong] app, #[strong] open, move |_| match open.iter().position(|w| w.active) {
        Some(_) if open.len() == 1 => open[0].minimize(),
        Some(i) => open[(i + 1) % open.len()].activate(),
        None => match (open.first(), &app) { (Some(w), _) => w.activate(), (None, Some(a)) => start::launch_app(a, &[]), _ => {} },
    }));

    let id = id.to_string();
    let right = gtk::GestureClick::builder().button(3).build();
    right.connect_pressed(glib::clone!(#[weak] b, move |_, _, _, _| {
        let list = vbox!(0;);
        let pop = gtk::Popover::builder().child(&list).build();
        pop.set_parent(&b);
        pop.connect_closed(|p| { let p = p.clone(); glib::idle_add_local_once(move || p.unparent()); });
        let add = |text: &str, class: &str, run: Box<dyn Fn()>| {
            let l = label(text, &[]);
            let item = gtk::Button::builder().child(&l).css_classes(["flat", class]).build();
            item.connect_clicked(glib::clone!(#[weak] pop, move |_| { pop.popdown(); run(); }));
            list.append(&item);
        };
        for w in &open {
            let title: String = w.title.chars().take(48).collect();
            let w = w.clone();
            add(if title.is_empty() { &name } else { &title }, "plain", Box::new(move || w.activate()));
        }
        if let Some(a) = app.clone() {
            add("New window", "plain", Box::new(move || start::launch_app(&a, &[])));
            for (text, place) in crate::pin_entries(&id) {
                let pin = id.clone();
                add(text, "plain", Box::new(move || crate::toggle_pin(place, &pin)));
            }
        }
        if !open.is_empty() {
            let all = open.clone();
            add("Quit", "plain", Box::new(move || for w in &all { w.close() }));
            add("Force quit…", "destructive", Box::new(|| launch(&["breteus-taskmgr", "--force-quit"])));
        }
        pop.popup();
    }));
    b.add_controller(right);
    b
}
