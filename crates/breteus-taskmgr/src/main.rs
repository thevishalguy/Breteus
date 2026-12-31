//! Task Manager: live figures from /proc and /sys, once a second.
mod services;

use breteus_ui::{graph::*, gtk, gtk::{gdk, gio, glib, prelude::*}, *};
use breteus_ipc::{HISTORY, HISTORY_SPAN, HISTORY_STEP, Point, sample::{self, Process, Sampler, Snapshot}};
use std::{cell::RefCell, collections::HashMap, rc::Rc};

fn main() -> glib::ExitCode {
    let force = std::env::args().any(|a| a == "--force-quit");
    let app = application(if force { "org.breteus.ForceQuit" } else { "org.breteus.TaskManager" }, gio::ApplicationFlags::FLAGS_NONE);
    quit_shortcut(&app);
    app.connect_activate(move |app| match app.windows().first() { Some(w) => w.present(), None => window(app, force) });
    app.run_with_args(&[""; 0])
}

fn window(app: &gtk::Application, force: bool) {
    let win = gtk::ApplicationWindow::builder().application(app).title(if force { "Force Quit" } else { "Task Manager" })
        .default_width(if force { 560 } else { 980 }).default_height(if force { 440 } else { 640 }).build();
    let processes = Processes::new(force);
    let mut views: Vec<Rc<dyn Fn(&Snapshot)>> = vec![Rc::new(glib::clone!(#[strong] processes, move |s| processes.update(s)))];
    if force {
        win.set_child(Some(&processes.root));
    } else {
        let stack = gtk::Stack::new();
        stack.add_titled(&processes.root, Some("processes"), "Processes");
        let (performance, update) = performance();
        views.push(update);
        stack.add_titled(&performance, Some("performance"), "Performance");
        stack.add_titled(&services::page(), Some("services"), "Services & Startup");
        let tabs = gtk::StackSwitcher::builder().stack(&stack).build();
        let bar = hbox!(8; tabs);
        bar.add_css_class("toolbar");
        win.set_child(Some(&vbox!(0; bar, stack)));
    }
    let sampler = Rc::new(RefCell::new(Some(Sampler::new())));
    let tick = glib::clone!(#[weak] win, #[upgrade_or] glib::ControlFlow::Break, move || {
        // Still busy with the previous sample: skip this one.
        if win.is_mapped() && let Some(mut s) = sampler.take() {
            let (sampler, views) = (sampler.clone(), views.clone());
            background(move || { let snap = s.sample(); (s, snap) }, move |(s, snap)| { sampler.replace(Some(s)); for v in &views { v(&snap); } });
        }
        glib::ControlFlow::Continue
    });
    win.present();
    tick();
    glib::timeout_add_seconds_local(1, tick);
}

// ---- Processes ----

type Text = fn(&Process) -> String;
/// Cells on screen, to be rewritten on every sample.
type Cells = Rc<RefCell<HashMap<gtk::ListItem, (gtk::Label, glib::Object, Text)>>>;

struct Processes { cells: Cells, root: gtk::Box, store: gio::ListStore, count: gtk::Label, windowed: bool, view: gtk::ColumnView }

impl Processes {
    fn new(windowed: bool) -> Rc<Self> {
        let store = gio::ListStore::new::<glib::BoxedAnyObject>();
        let search = gtk::SearchEntry::builder().placeholder_text("Filter by name, PID or user").hexpand(true).build();
        let filter = gtk::CustomFilter::new(glib::clone!(#[weak] search, #[upgrade_or] true, move |o| {
            let q = search.text().to_lowercase();
            q.is_empty() || with(o, |p| p.name.to_lowercase().contains(&q) || p.pid.to_string() == q || p.user.contains(&q))
        }));
        search.connect_search_changed(glib::clone!(#[weak] filter, move |_| filter.changed(gtk::FilterChange::Different)));
        let view = gtk::ColumnView::builder().show_column_separators(false).build();
        let cells = Cells::default();
        type Order = fn(&Process, &Process) -> std::cmp::Ordering;
        let columns: [(&str, bool, Text, Order); 7] = [
            ("Name", false, |p| p.name.clone(), |a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase())),
            ("PID", true, |p| p.pid.to_string(), |a, b| a.pid.cmp(&b.pid)),
            ("User", false, |p| p.user.clone(), |a, b| a.user.cmp(&b.user)),
            ("CPU", true, |p| format!("{:.1}%", p.cpu), |a, b| a.cpu.total_cmp(&b.cpu)),
            ("Memory", true, |p| bytes(p.memory), |a, b| a.memory.cmp(&b.memory)),
            ("Disk", true, |p| p.disk.map_or("–".into(), |d| format!("{}/s", bytes(d))), |a, b| a.disk.cmp(&b.disk)),
            ("Status", false, |p| p.status().into(), |a, b| a.state.cmp(&b.state)),
        ];
        for (i, (title, right, text, order)) in columns.into_iter().enumerate() {
            let factory = gtk::SignalListItemFactory::new();
            factory.connect_setup(move |_, item| {
                let l = ellipsized("", if i == 0 { &[] } else { &["mono"] });
                if right { l.set_xalign(1.0); }
                item.downcast_ref::<gtk::ListItem>().expect("list item").set_child(Some(&l));
            });
            factory.connect_bind(glib::clone!(#[strong] cells, move |_, item| {
                let item = item.downcast_ref::<gtk::ListItem>().expect("list item");
                if let (Some(o), Some(l)) = (item.item(), item.child().and_downcast::<gtk::Label>()) {
                    l.set_text(&with(&o, text));
                    cells.borrow_mut().insert(item.clone(), (l, o, text));
                }
            }));
            factory.connect_unbind(glib::clone!(#[strong] cells, move |_, item| { cells.borrow_mut().remove(item.downcast_ref::<gtk::ListItem>().expect("list item")); }));
            let sorter = gtk::CustomSorter::new(move |a, b| with(a, |a| with(b, |b| order(a, b))).into());
            let col = gtk::ColumnViewColumn::builder().title(title).factory(&factory).sorter(&sorter).resizable(true).expand(i == 0).build();
            if i > 0 { col.set_fixed_width(if windowed && [2, 5, 6].contains(&i) { 0 } else { 96 }); }
            if windowed && [2, 5, 6].contains(&i) { col.set_visible(false); }
            view.append_column(&col);
            if i == 3 { view.sort_by_column(Some(&col), gtk::SortType::Descending); }
        }
        let model = gtk::SortListModel::new(Some(gtk::FilterListModel::new(Some(store.clone()), Some(filter))), view.sorter());
        let selection = gtk::SingleSelection::builder().model(&model).autoselect(false).can_unselect(true).build();
        view.set_model(Some(&selection));

        let end = button("End task", &[]);
        let kill = button("Force quit", &["destructive"]);
        for (b, signal) in [(&end, libc::SIGTERM), (&kill, libc::SIGKILL)] {
            b.set_sensitive(false);
            b.connect_clicked(glib::clone!(#[weak] selection, move |b| if let Some(o) = selection.selected_item() { with(&o, |p| stop(b, p, signal)); }));
        }
        selection.connect_selection_changed(glib::clone!(#[weak] end, #[weak] kill, move |s, _, _| { let on = s.selected_item().is_some(); end.set_sensitive(on); kill.set_sensitive(on); }));

        let menu = gtk::GestureClick::builder().button(3).build();
        menu.connect_pressed(glib::clone!(#[weak] view, #[weak] selection, move |_, _, x, y| {
            let Some(o) = selection.selected_item() else { return };
            let items = vbox!(0;);
            let pop = gtk::Popover::builder().child(&items).build();
            pop.set_parent(&view);
            pop.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
            pop.connect_closed(|p| { let p = p.clone(); glib::idle_add_local_once(move || p.unparent()); });
            for (text, class, signal) in [("End task", "plain", libc::SIGTERM), ("Force quit", "destructive", libc::SIGKILL)] {
                let b = button(text, &["flat", class]);
                b.connect_clicked(glib::clone!(#[weak] pop, #[weak] view, #[strong] o, move |_| { pop.popdown(); with(&o, |p| stop(&view, p, signal)); }));
                items.append(&b);
            }
            pop.popup();
        }));
        view.add_controller(menu);

        let count = label("", &["mono"]);
        let bar = hbox!(8; search);
        bar.add_css_class("toolbar");
        let foot = hbox!(8; expand(count.clone()), end, kill);
        foot.add_css_class("statusbar");
        let table = gtk::ScrolledWindow::builder().child(&view).vexpand(true).build();
        Rc::new(Self { cells, root: vbox!(0; bar, table, foot), store, count, windowed, view })
    }

    /// Update rows in place so that selection and scroll position survive each second.
    fn update(&self, s: &Snapshot) {
        let mine = user_name();
        let mut new: HashMap<i32, &Process> = s.processes.iter().filter(|p| !self.windowed || (p.user == mine && p.graphical)).map(|p| (p.pid, p)).collect();
        let mut i = 0;
        while let Some(o) = self.store.item(i).and_downcast::<glib::BoxedAnyObject>() {
            let (pid, start) = { let p = o.borrow::<Process>(); (p.pid, p.start) };
            match new.remove(&pid) {
                Some(p) if p.start == start => { o.replace(p.clone()); i += 1; }
                other => { self.store.remove(i); if let Some(p) = other { new.insert(pid, p); } }
            }
        }
        let added: Vec<_> = new.into_values().map(|p| glib::BoxedAnyObject::new(p.clone())).collect();
        self.store.extend_from_slice(&added);
        // Tell the sorter that values changed underneath it.
        let at_top = self.view.vadjustment().is_none_or(|a| a.value() < 1.0);
        self.store.items_changed(0, self.store.n_items(), self.store.n_items());
        // GTK leaves a row alone while it shows the same object, so its text is ours to refresh.
        for (label, o, text) in self.cells.borrow().values() { label.set_text(&with(o, *text)); }
        // GTK keeps the first visible process in view, wherever it sorts to; a list at its top should stay there.
        if at_top && self.store.n_items() > 0 { self.view.scroll_to(0, None, gtk::ListScrollFlags::NONE, None); }
        self.count.set_text(&format!("{} processes · CPU {:.0}% · {} / {}", s.processes.len(), s.cpu, bytes(s.mem_used), bytes(s.mem_total)));
    }
}

fn with<R>(o: &glib::Object, f: impl FnOnce(&Process) -> R) -> R { f(&o.downcast_ref::<glib::BoxedAnyObject>().expect("process row").borrow::<Process>()) }

fn stop(near: &impl IsA<gtk::Widget>, p: &Process, signal: i32) {
    let parent = window_of(near);
    let (pid, start, name) = (p.pid, p.start, p.name.clone());
    let act = glib::clone!(#[strong] parent, #[strong] name, move || {
        // The PID may have been reused since the table was drawn.
        if sample::start_of(pid) != Some(start) { return; }
        // SAFETY: plain system call on a PID checked above.
        if unsafe { libc::kill(pid, signal) } == 0 { return; }
        if std::io::Error::last_os_error().raw_os_error() != Some(libc::EPERM) { return; }
        let (parent, name) = (parent.clone(), name.clone());
        background(move || breteus_ui::run(&["pkexec", "kill", &format!("-{signal}"), "--", &pid.to_string()]), move |r| if let Err(e) = r { alert(parent.as_ref(), &format!("{name} was not stopped"), &e) });
    });
    if signal == libc::SIGKILL { confirm(parent.as_ref(), &format!("Force quit {name}?"), "Unsaved work in it will be lost.", "Force Quit", act) } else { act() }
}

// ---- Performance ----

fn percent(a: u64, b: u64) -> f64 { if b == 0 { 0.0 } else { a as f64 * 100.0 / b as f64 } }
fn now() -> i64 { glib::real_time() / 1_000_000 }
fn load() -> Vec<Point> { breteus_ipc::history(&std::fs::read_to_string(HISTORY).unwrap_or_default(), now()) }

/// The apps behind the last half hour: (name, average CPU, largest memory), busiest first.
fn busiest(points: &[Point]) -> Vec<(String, f64, u64)> {
    let mut all: HashMap<&str, (f64, u64)> = HashMap::new();
    for p in points {
        // An app may run as several processes at once.
        let mut one: HashMap<&str, (f64, u64)> = HashMap::new();
        for (name, cpu, memory) in &p.top { let e = one.entry(if name.starts_with("kworker/") { "Linux kernel" } else { name }).or_default(); e.0 += *cpu as f64; e.1 += memory; }
        for (name, (cpu, memory)) in one { let e = all.entry(name).or_default(); e.0 += cpu; e.1 = e.1.max(memory); }
    }
    let mut out: Vec<_> = all.into_iter().map(|(n, (cpu, memory))| (n.to_string(), cpu / points.len() as f64, memory)).collect();
    out.sort_by(|a, b| b.1.total_cmp(&a.1).then(b.2.cmp(&a.2)));
    out.truncate(10);
    out
}

/// One line per ten seconds, for a spreadsheet.
fn csv(points: &[Point]) -> String {
    let mut out = String::from("time,cpu_percent,memory_bytes,memory_total_bytes,swap_bytes,disk_read_bytes_per_s,disk_write_bytes_per_s,network_down_bytes_per_s,network_up_bytes_per_s,gpu_percent,busiest_processes\n");
    for p in points {
        let time = glib::DateTime::from_unix_local(p.time).and_then(|t| t.format("%Y-%m-%d %H:%M:%S")).unwrap_or_default();
        let top: Vec<String> = p.top.iter().map(|(n, cpu, memory)| format!("{} {cpu:.1}% {}", n.replace('"', "'"), bytes(*memory))).collect();
        out += &format!("{time},{:.1},{},{},{},{},{},{},{},{},\"{}\"\n", p.cpu, p.mem_used, p.mem_total, p.swap_used, p.disk_read, p.disk_write, p.net_down, p.net_up, p.gpu.map_or(String::new(), |g| format!("{g:.0}")), top.join("; "));
    }
    out
}

fn save(near: &gtk::Button) {
    let win = window_of(near);
    let name = glib::DateTime::now_local().and_then(|t| t.format("performance-%Y-%m-%d-%H%M.csv")).unwrap_or_else(|_| "performance.csv".into());
    let ask = gtk::FileDialog::builder().title("Save the last 30 minutes").initial_name(name).build();
    ask.save(win.clone().as_ref(), gio::Cancellable::NONE, move |r| if let Some(path) = r.ok().and_then(|f| f.path()) && let Err(e) = std::fs::write(path, csv(&load())) { alert(win.as_ref(), "Not saved", &e.to_string()); });
}

fn performance() -> (gtk::ScrolledWindow, Rc<dyn Fn(&Snapshot)>) {
    let grid = |cols: u32| gtk::FlowBox::builder().selection_mode(gtk::SelectionMode::None).homogeneous(true).min_children_per_line(cols).max_children_per_line(cols).column_spacing(12).row_spacing(12).build();
    let main = grid(2);
    let make = |t: &str, max: f64| { let g = Graph::new(t, max, 96, if max > 0.0 { as_percent } else { as_rate }); main.append(&g.root); g };
    let (cpu, mem, swap) = (make("CPU", 100.0), make("MEMORY", 100.0), make("SWAP", 100.0));
    let (read, write, down, up) = (make("DISK READ", 0.0), make("DISK WRITE", 0.0), make("NETWORK DOWN", 0.0), make("NETWORK UP", 0.0));
    let gpu = make("GPU", 100.0);
    gpu.root.parent().inspect(|p| p.set_visible(false));
    let cores_box = grid(4);
    let cores: RefCell<Vec<Graph>> = RefCell::default();
    let cores_all = vbox!(16; label("CORES", &["label", "muted"]), cores_box);
    let apps = gtk::Grid::builder().column_spacing(24).row_spacing(6).build();
    let apps_all = vbox!(12; label("BUSIEST PROCESSES", &["label", "muted"]), apps);
    apps_all.set_visible(false);

    let minute = gtk::ToggleButton::builder().label("Last minute").active(true).build();
    let half = gtk::ToggleButton::builder().label("Last 30 minutes").group(&minute).build();
    let export = button("Save as CSV…", &[]);
    export.connect_clicked(save);
    let page = vbox!(16; hbox!(4; minute, half, spacer(), export), main, cores_all, apps_all);
    for m in [gtk::Widget::set_margin_top, gtk::Widget::set_margin_bottom, gtk::Widget::set_margin_start, gtk::Widget::set_margin_end] { m(page.upcast_ref(), 16); }

    let graphs = Rc::new((cpu, mem, swap, read, write, down, up, gpu));
    let fill: Rc<dyn Fn()> = Rc::new(glib::clone!(#[strong] graphs, #[weak] half, #[weak] cores_all, #[weak] apps_all, #[weak] apps, move || {
        let on = half.is_active();
        cores_all.set_visible(!on);
        apps_all.set_visible(on);
        let (points, start) = (if on { load() } else { Vec::new() }, now() - HISTORY_SPAN);
        let line = |f: fn(&Point) -> f64| on.then(|| points.iter().map(|p| (((p.time - start) as f64 / HISTORY_SPAN as f64).clamp(0.0, 1.0), f(p))).collect());
        let (cpu, mem, swap, read, write, down, up, gpu) = &*graphs;
        cpu.past(line(|p| p.cpu as f64));
        mem.past(line(|p| percent(p.mem_used, p.mem_total)));
        swap.past(line(|p| percent(p.swap_used, p.swap_total)));
        for (g, f) in [(read, (|p| p.disk_read as f64) as fn(&Point) -> f64), (write, |p| p.disk_write as f64), (down, |p| p.net_down as f64), (up, |p| p.net_up as f64), (gpu, |p| p.gpu.unwrap_or(0.0) as f64)] { g.past(line(f)); }
        if !on { return; }
        while let Some(c) = apps.first_child() { apps.remove(&c); }
        for (i, t) in ["Name", "Average CPU", "Most memory"].iter().enumerate() { apps.attach(&label(t, &["body-sm", "muted"]), i as i32, 0, 1, 1); }
        for (row, (name, cpu, memory)) in busiest(&points).into_iter().enumerate() {
            for (i, t) in [name, format!("{cpu:.1}%"), bytes(memory)].iter().enumerate() { apps.attach(&label(t, if i == 0 { &[] } else { &["mono"] }), i as i32, row as i32 + 1, 1, 1); }
        }
        if points.is_empty() { apps.attach(&label("Nothing recorded yet; the first values arrive ten seconds after start-up", &["muted"]), 0, 1, 3, 1); }
    }));
    half.connect_toggled(glib::clone!(#[strong] fill, move |_| fill()));
    let ticks = std::cell::Cell::new(0);
    (scrolled(&page), Rc::new(move |s| {
        let (cpu, mem, swap, read, write, down, up, gpu) = &*graphs;
        cpu.push(s.cpu, &format!("{:.0}%", s.cpu));
        mem.push(percent(s.mem_used, s.mem_total), &format!("{} / {}", bytes(s.mem_used), bytes(s.mem_total)));
        swap.push(percent(s.swap_used, s.swap_total), &if s.swap_total == 0 { "None".into() } else { format!("{} / {}", bytes(s.swap_used), bytes(s.swap_total)) });
        for (g, v) in [(read, s.disk_read), (write, s.disk_write), (down, s.net_down), (up, s.net_up)] { g.push(v as f64, &format!("{}/s", bytes(v))); }
        if let Some(g) = &s.gpu {
            gpu.root.parent().inspect(|p| p.set_visible(true));
            gpu.push(g.busy, &match g.memory { Some((u, t)) => format!("{:.0}% · {} / {}", g.busy, bytes(u), bytes(t)), None => format!("{:.0}%", g.busy) });
        }
        let mut cores = cores.borrow_mut();
        while cores.len() < s.cores.len() { let g = Graph::new(&format!("CPU {}", cores.len()), 100.0, 48, as_percent); cores_box.append(&g.root); cores.push(g); }
        for (g, v) in cores.iter().zip(&s.cores) { g.push(*v, &format!("{v:.0}%")); }
        ticks.set(ticks.get() + 1);
        if half.is_active() && ticks.get() % HISTORY_STEP == 0 { fill(); }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn point(time: i64, top: &[(&str, f32, u64)]) -> Point {
        Point { time, cpu: 12.34, mem_used: 1, mem_total: 2, swap_used: 0, swap_total: 0, disk_read: 0, disk_write: 0, net_down: 0, net_up: 0, gpu: None, top: top.iter().map(|t| (t.0.into(), t.1, t.2)).collect() }
    }

    #[test]
    fn history_figures() {
        let points = [point(0, &[("chrome", 30.0, 100), ("chrome", 10.0, 50), ("a\"b", 1.0, 7)]), point(10, &[("chrome", 0.0, 120), ("vlc", 50.0, 10)])];
        assert_eq!(busiest(&points), [("vlc".to_string(), 25.0, 10), ("chrome".into(), 20.0, 150), ("a\"b".into(), 0.5, 7)]);
        let text = csv(&points);
        assert_eq!(text.lines().count(), 3);
        assert!(text.lines().nth(1).unwrap().ends_with(",12.3,1,2,0,0,0,0,0,,\"chrome 30.0% 100 B; chrome 10.0% 50 B; a'b 1.0% 7 B\""), "{text}");
    }
}
