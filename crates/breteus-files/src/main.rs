//! File Explorer: local folders, trash, removable drives.
mod drives;
mod ops;

use breteus_ui::{gtk, gtk::{gdk, gio, glib, prelude::*}, *};
use std::{cell::{Cell, OnceCell, RefCell}, path::PathBuf, rc::{Rc, Weak}};

/// Address of the page with all drives.
const COMPUTER: &str = "computer:///";
/// Icon sizes that Ctrl and the wheel step through; the first is the list.
const SIZES: [i32; 5] = [0, 64, 96, 128, 192];
const ATTRS: &str = "standard::*,time::modified,unix::mode,trash::orig-path";

struct Files {
    win: gtk::ApplicationWindow, dir: RefCell<gio::File>, back: RefCell<Vec<gio::File>>, forward: RefCell<Vec<gio::File>>,
    list: gtk::DirectoryList, filter: gtk::CustomFilter, selection: gtk::MultiSelection, views: gtk::Stack, places: gtk::ListBox, targets: RefCell<Vec<(gio::File, Option<gio::Mount>)>>,
    crumbs: gtk::Box, path_stack: gtk::Stack, path: gtk::Entry, search: gtk::SearchEntry, status: gtk::Label, hidden: Cell<bool>, preview: gtk::Box, preview_on: Cell<bool>,
    nav: [gtk::Button; 3], busy: gtk::ProgressBar, drives: gtk::FlowBox, size: Rc<Cell<usize>>, grid: gtk::GridView, me: Me,
}
/// The controller, for widgets that are built before it.
type Me = Rc<OnceCell<Weak<Files>>>;

fn main() -> glib::ExitCode {
    let app = application("org.breteus.Files", gio::ApplicationFlags::HANDLES_OPEN);
    quit_shortcut(&app);
    app.connect_activate(|app| { Files::open_window(app, gio::File::for_path(glib::home_dir())); });
    app.connect_open(|app, files, _| for f in files {
        // A file argument opens its folder; an archive is unpacked there first.
        let folder = is_computer(f) || f.query_file_type(gio::FileQueryInfoFlags::NONE, gio::Cancellable::NONE) == gio::FileType::Directory;
        Files::open_window(app, if folder || f.has_uri_scheme("trash") { f.clone() } else { f.parent().unwrap_or_else(|| f.clone()) })
            .unpack(f.path().filter(|p| !folder && ops::is_archive(p)));
    });
    app.run()
}

fn info_of(o: &glib::Object) -> gio::FileInfo { o.clone().downcast().expect("file info") }
fn file_of(i: &gio::FileInfo) -> gio::File { i.attribute_object("standard::file").and_downcast().expect("DirectoryList sets standard::file") }
fn is_computer(f: &gio::File) -> bool { f.has_uri_scheme("computer") }
fn is_dir(i: &gio::FileInfo) -> bool { i.file_type() == gio::FileType::Directory }

fn image(i: &gio::FileInfo, size: i32) -> gtk::Image {
    if is_dir(i) { let w = icon("folder", size); w.add_css_class("accent-text"); return w; }
    let kind = i.content_type().unwrap_or_default();
    let name = if kind.starts_with("image/") { "image" } else if kind.starts_with("audio/") { "music_note" } else if kind.starts_with("video/") { "movie" }
        else if kind.contains("zip") || kind.contains("tar") || kind.contains("compressed") { "archive" } else if kind.contains("x-") && kind.starts_with("text/") { "code" } else { "description" };
    let w = icon(name, size);
    w.add_css_class("info-text");
    w
}

impl Files {
    fn open_window(app: &gtk::Application, start: gio::File) -> Rc<Self> {
        let win = gtk::ApplicationWindow::builder().application(app).title("Files").default_width(1040).default_height(640).build();
        let list = gtk::DirectoryList::builder().attributes(ATTRS).monitored(true).build();
        let filter = gtk::CustomFilter::new(|_| true);
        let filtered = gtk::FilterListModel::new(Some(list.clone()), Some(filter.clone()));
        let columns = gtk::ColumnView::builder().enable_rubberband(true).build();
        let folders_first = gtk::CustomSorter::new(|a, b| is_dir(&info_of(b)).cmp(&is_dir(&info_of(a))).into());
        let by_name = gtk::CustomSorter::new(|a, b| natural(&info_of(a).display_name(), &info_of(b).display_name()).into());
        let sorter = gtk::MultiSorter::new();
        sorter.append(folders_first);
        if let Some(s) = columns.sorter() { sorter.append(s); }
        let sorted = gtk::SortListModel::new(Some(filtered), Some(sorter));
        let selection = gtk::MultiSelection::new(Some(sorted));
        let me = Me::default();
        let size = Rc::new(Cell::new(0));

        type Text = fn(&gio::FileInfo) -> String;
        let by_size = gtk::CustomSorter::new(|a, b| info_of(a).size().cmp(&info_of(b).size()).into());
        let by_time = gtk::CustomSorter::new(|a, b| info_of(a).modification_date_time().map(|t| t.to_unix()).cmp(&info_of(b).modification_date_time().map(|t| t.to_unix())).into());
        let by_type = gtk::CustomSorter::new(|a, b| info_of(a).content_type().cmp(&info_of(b).content_type()).into());
        let specs: [(&str, gtk::CustomSorter, i32, Text); 4] = [
            ("Name", by_name, -1, |i| i.display_name().into()),
            ("Modified", by_time, 160, |i| i.modification_date_time().and_then(|t| t.to_local().ok()).and_then(|t| t.format("%Y-%m-%d %H:%M").ok()).unwrap_or_default().into()),
            ("Type", by_type, 170, |i| i.content_type().map(|t| gio::content_type_get_description(&t).into()).unwrap_or_default()),
            ("Size", by_size, 100, |i| if is_dir(i) { "–".into() } else { bytes(i.size() as u64) }),
        ];
        for (n, (title, sorter, width, text)) in specs.into_iter().enumerate() {
            let factory = gtk::SignalListItemFactory::new();
            factory.connect_bind(glib::clone!(#[strong] me, #[strong] selection, move |_, item| {
                let item = item.downcast_ref::<gtk::ListItem>().expect("list item");
                let Some(o) = item.item() else { return };
                let i = info_of(&o);
                let cell: gtk::Widget = if n == 0 { hbox!(8; image(&i, 18), ellipsized(&text(&i), &[])).upcast() } else { ellipsized(&text(&i), &["mono", "muted"]).upcast() };
                mouse(&cell, &i, item, &selection, &me);
                item.set_child(Some(&cell));
            }));
            let c = gtk::ColumnViewColumn::builder().title(title).factory(&factory).sorter(&sorter).resizable(true).expand(n == 0).build();
            if width > 0 { c.set_fixed_width(width); }
            columns.append_column(&c);
            if n == 0 { columns.sort_by_column(Some(&c), gtk::SortType::Ascending); }
        }
        columns.set_model(Some(&selection));
        let factory = gtk::SignalListItemFactory::new();
        factory.connect_bind(glib::clone!(#[strong] me, #[strong] selection, #[strong] size, move |_, item| {
            let item = item.downcast_ref::<gtk::ListItem>().expect("list item");
            let Some(o) = item.item() else { return };
            let i = info_of(&o);
            let name = ellipsized(&i.display_name(), &["body-sm"]);
            name.set_xalign(0.5);
            name.set_lines(2);
            name.set_wrap(true);
            name.set_wrap_mode(gtk::pango::WrapMode::WordChar);
            let px = SIZES[size.get().max(1)];
            let b = vbox!(8; thumbnail(&i, px), name);
            b.set_size_request(px + 48, px + 52);
            for m in [gtk::Widget::set_margin_top, gtk::Widget::set_margin_bottom] { m(b.upcast_ref(), 8); }
            mouse(b.upcast_ref(), &i, item, &selection, &me);
            item.set_child(Some(&b));
        }));
        let grid = gtk::GridView::builder().model(&selection).factory(&factory).max_columns(12).enable_rubberband(true).build();
        let views = gtk::Stack::new();
        views.add_named(&gtk::ScrolledWindow::builder().child(&columns).hexpand(true).vexpand(true).build(), Some("list"));
        views.add_named(&gtk::ScrolledWindow::builder().child(&grid).hexpand(true).vexpand(true).hscrollbar_policy(gtk::PolicyType::Never).build(), Some("grid"));

        let drives = gtk::FlowBox::builder().selection_mode(gtk::SelectionMode::None).homogeneous(true).min_children_per_line(1).max_children_per_line(3).column_spacing(12).row_spacing(12).valign(gtk::Align::Start).build();
        let all_drives = vbox!(12; label("Drives", &["title"]), drives);
        all_drives.add_css_class("auth");
        views.add_named(&scrolled(&all_drives), Some("drives"));

        let nav = [icon_button("arrow_back", "Back (Alt+Left)"), icon_button("arrow_forward", "Forward (Alt+Right)"), icon_button("arrow_upward", "Up (Alt+Up)")];
        let crumbs = hbox!(0;);
        let path = gtk::Entry::builder().hexpand(true).build();
        path.update_property(&[gtk::accessible::Property::Label("Folder path")]);
        let path_stack = gtk::Stack::builder().hexpand(true).build();
        let crumb_scroll = gtk::ScrolledWindow::builder().child(&crumbs).vscrollbar_policy(gtk::PolicyType::Never).hscrollbar_policy(gtk::PolicyType::External).build();
        path_stack.add_named(&crumb_scroll, Some("crumbs"));
        path_stack.add_named(&path, Some("edit"));
        let edit = icon_button("edit_note", "Edit path (Ctrl+L)");
        let search = gtk::SearchEntry::builder().placeholder_text("Search this folder").width_request(208).build();
        let mode = icon_button("grid_view", "List or grid");
        let more = icon_button("tune", "Preview panel (F3)");
        let bar = hbox!(4; nav[0], nav[1], nav[2], path_stack, edit, search, mode, more);
        bar.add_css_class("toolbar");

        let places = gtk::ListBox::builder().css_classes(["sidebar"]).build();
        let side = gtk::ScrolledWindow::builder().child(&places).width_request(210).hscrollbar_policy(gtk::PolicyType::Never).build();
        let preview = vbox!(12;);
        preview.set_css_classes(&["panel", "auth"]);
        preview.set_size_request(260, -1);
        preview.set_visible(false);
        let status = label("", &["mono"]);
        let busy = gtk::ProgressBar::builder().visible(false).valign(gtk::Align::Center).width_request(180).build();
        let foot = hbox!(12; expand(status.clone()), busy);
        foot.add_css_class("statusbar");
        win.set_child(Some(&vbox!(0; bar, hbox!(0; side, views, preview), foot)));

        let this = Rc::new(Self { win, dir: RefCell::new(start.clone()), back: RefCell::default(), forward: RefCell::default(), list, filter, selection, views, places, targets: RefCell::default(), crumbs, path_stack, path, search,
            status, hidden: Cell::new(false), preview, preview_on: Cell::new(false), nav, busy, drives, size, grid: grid.clone(), me });
        let _ = this.me.set(Rc::downgrade(&this));
        this.filter.set_filter_func(glib::clone!(#[weak] this, #[upgrade_or] true, move |o| {
            let i = info_of(o);
            let q = this.search.text().to_lowercase();
            (this.hidden.get() || !(i.is_hidden() || i.is_backup())) && (q.is_empty() || i.display_name().to_lowercase().contains(&q))
        }));
        this.search.connect_search_changed(glib::clone!(#[weak] this, move |_| { this.filter.changed(gtk::FilterChange::Different); this.update_status(); }));
        this.nav[0].connect_clicked(glib::clone!(#[weak] this, move |_| this.step(true)));
        this.nav[1].connect_clicked(glib::clone!(#[weak] this, move |_| this.step(false)));
        this.nav[2].connect_clicked(glib::clone!(#[weak] this, move |_| this.up()));
        edit.connect_clicked(glib::clone!(#[weak] this, move |_| this.edit_path()));
        this.path.connect_activate(glib::clone!(#[weak] this, move |e| {
            let text = e.text();
            let f = if text.contains("://") { gio::File::for_uri(&text) } else { gio::File::for_path(match text.strip_prefix('~') { Some(r) => glib::home_dir().join(r.trim_start_matches('/')), None => PathBuf::from(&*text) }) };
            this.path_stack.set_visible_child_name("crumbs");
            this.go(f);
        }));
        this.views.connect_visible_child_notify(glib::clone!(#[weak] mode, move |v| if let Some(i) = mode.child().and_downcast::<gtk::Image>() { i.set_icon_name(Some(&icon_name(if v.visible_child_name().as_deref() == Some("grid") { "list" } else { "grid_view" }))); }));
        mode.connect_clicked(glib::clone!(#[weak] this, move |_| this.resize(if this.size.get() == 0 { 1 } else { 0 })));
        let wheel = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::VERTICAL | gtk::EventControllerScrollFlags::DISCRETE);
        wheel.set_propagation_phase(gtk::PropagationPhase::Capture);
        wheel.connect_scroll(glib::clone!(#[weak] this, #[upgrade_or] glib::Propagation::Proceed, move |w, _, dy| {
            if !w.current_event_state().contains(gdk::ModifierType::CONTROL_MASK) { return glib::Propagation::Proceed; }
            this.resize(if dy < 0.0 { (this.size.get() + 1).min(SIZES.len() - 1) } else { this.size.get().saturating_sub(1) });
            glib::Propagation::Stop
        }));
        this.views.add_controller(wheel);
        // The two buttons at the side of a mouse.
        for (button, back) in [(8, true), (9, false)] {
            let side = gtk::GestureClick::builder().button(button).propagation_phase(gtk::PropagationPhase::Capture).build();
            side.connect_pressed(glib::clone!(#[weak] this, move |_, _, _, _| this.step(back)));
            this.win.add_controller(side);
        }
        more.connect_clicked(glib::clone!(#[weak] this, move |_| this.toggle_preview()));
        this.selection.connect_selection_changed(glib::clone!(#[weak] this, move |_, _, _| { this.update_status(); this.update_preview(); }));
        this.list.connect_items_changed(glib::clone!(#[weak] this, move |_, _, _, _| this.update_status()));
        this.list.connect_error_notify(glib::clone!(#[weak] this, move |l| if let Some(e) = l.error() { this.status.set_text(e.message()); }));
        columns.connect_activate(glib::clone!(#[weak] this, move |_, n| this.activate(n)));
        grid.connect_activate(glib::clone!(#[weak] this, move |_, n| this.activate(n)));
        this.places.connect_row_activated(glib::clone!(#[weak] this, move |_, r| { let t = this.targets.borrow().get(r.index() as usize).map(|t| t.0.clone()); if let Some(f) = t { this.go(f); } }));
        let monitor = gio::VolumeMonitor::get();
        // A volume learns of its new mount only a moment after the monitor reports it.
        let later = Rc::new(glib::clone!(#[weak] this, move || { glib::timeout_add_local_once(std::time::Duration::from_millis(300), move || this.fill_places()); }));
        monitor.connect_mount_added(glib::clone!(#[strong] later, move |_, _| later()));
        monitor.connect_volume_added(glib::clone!(#[strong] later, move |_, _| later()));
        monitor.connect_volume_removed(move |_, _| later());
        monitor.connect_mount_removed(glib::clone!(#[weak] this, move |_, m| {
            this.fill_places();
            if this.dir.borrow().has_prefix(&m.root()) || this.dir.borrow().equal(&m.root()) { this.go(gio::File::for_path(glib::home_dir())); }
        }));
        std::mem::forget(monitor);
        for v in [columns.upcast_ref::<gtk::Widget>(), grid.upcast_ref()] {
            let click = gtk::GestureClick::builder().button(3).build();
            click.connect_pressed(glib::clone!(#[weak] this, #[weak] v, move |_, _, x, y| {
                // Beside the items, the menu is about the folder.
                let mut hit = v.pick(x, y, gtk::PickFlags::DEFAULT);
                while hit.as_ref().is_some_and(|w| *w != v && !w.type_().name().contains("ListItem") && !w.type_().name().contains("RowWidget")) { hit = hit.and_then(|w| w.parent()); }
                if hit.is_none_or(|w| w == v) { this.selection.unselect_all(); }
                this.menu(&v, x, y)
            }));
            v.add_controller(click);
            drop_target(v, &this.me, |this| this.dir.borrow().clone());
        }
        on_key(&this.win, glib::clone!(#[weak] this, #[upgrade_or] false, move |_, key, mods| this.shortcut(key, mods)));
        this.fill_places();
        let go = gio::SimpleAction::new("go", Some(glib::VariantTy::STRING));
        go.connect_activate(glib::clone!(#[weak] this, move |_, v| if let Some(u) = v.and_then(|v| v.str()) { this.go(gio::File::for_uri(u)); }));
        this.win.add_action(&go);
        this.show(start);
        this.win.present();
        // The window owns the controller for as long as it is open.
        let keep = RefCell::new(Some(this.clone()));
        this.win.connect_destroy(move |_| { keep.take(); });
        this
    }

    /// List or icons, by place in SIZES.
    fn resize(&self, to: usize) {
        if is_computer(&self.dir.borrow()) || to == self.size.replace(to) { return; }
        self.views.set_visible_child_name(if to == 0 { "list" } else { "grid" });
        // Icons are drawn for one size, so draw them again.
        let factory = self.grid.factory();
        self.grid.set_factory(gtk::ListItemFactory::NONE);
        self.grid.set_factory(factory.as_ref());
    }

    fn fill_drives(&self) {
        self.drives.remove_all();
        for d in drives::list() {
            let text = vbox!(6; label(&d.name, &["title"]));
            if let Some(b) = d.bar() { text.append(&b); }
            text.append(&label(&d.detail(), &["mono", "muted"]));
            let card = gtk::Button::builder().css_classes(["card", "drop"]).child(&hbox!(12; { let i = icon(d.icon, 32); i.add_css_class("accent-text"); i }, expand(text))).build();
            if let Some(root) = d.root.clone() { drop_target(card.upcast_ref(), &self.me, move |_| root.clone()); }
            card.connect_clicked(glib::clone!(#[strong(rename_to = me)] self.me, move |_| {
                let Some(this) = me.get().and_then(Weak::upgrade) else { return };
                if let Some(root) = &d.root { return this.go(root.clone()); }
                let Some(v) = d.volume.clone() else { return };
                let v2 = v.clone();
                v.mount(gio::MountMountFlags::NONE, Some(&gtk::MountOperation::new(Some(&this.win))), gio::Cancellable::NONE, move |r| match r {
                    Ok(()) => if let Some(m) = v2.get_mount() { this.go(m.root()) },
                    Err(e) => if !e.matches(gio::IOErrorEnum::FailedHandled) { alert(Some(this.win.upcast_ref()), "The drive could not be opened", e.message()) },
                });
            }));
            self.drives.append(&card);
        }
    }

    fn fill_places(&self) {
        if is_computer(&self.dir.borrow()) { self.fill_drives(); }
        self.places.remove_all();
        let mut targets = Vec::new();
        let mut add = |name: &str, text: &str, f: gio::File, mount: Option<gio::Mount>, usage: Option<gtk::ProgressBar>| {
            let row = hbox!(8; icon(name, 18), expand(ellipsized(text, &[])));
            row.add_css_class("drop");
            let to = f.clone();
            if !is_computer(&f) { drop_target(row.upcast_ref(), &self.me, move |_| to.clone()); }
            if let Some(m) = mount.clone() {
                let eject = icon_button("eject", "Eject");
                eject.add_css_class("flat");
                eject.connect_clicked(glib::clone!(#[weak(rename_to = win)] self.win, move |_| {
                    let done = move |r: Result<(), glib::Error>| match r { Ok(()) => alert(Some(win.upcast_ref()), "Safe to remove", "All data has been written to the drive."), Err(e) => alert(Some(win.upcast_ref()), "The drive is still in use", e.message()) };
                    if m.can_eject() { m.eject_with_operation(gio::MountUnmountFlags::NONE, gio::MountOperation::NONE, gio::Cancellable::NONE, done) } else { m.unmount_with_operation(gio::MountUnmountFlags::NONE, gio::MountOperation::NONE, gio::Cancellable::NONE, done) }
                }));
                row.append(&eject);
            }
            match usage { Some(b) => self.places.append(&vbox!(6; row, b)), None => self.places.append(&row) }
            targets.push((f, mount));
        };
        add("home", "Home", gio::File::for_path(glib::home_dir()), None, None);
        for (name, text, dir) in [("desktop_windows", "Desktop", glib::UserDirectory::Desktop), ("description", "Documents", glib::UserDirectory::Documents), ("download", "Downloads", glib::UserDirectory::Downloads),
            ("image", "Pictures", glib::UserDirectory::Pictures), ("music_note", "Music", glib::UserDirectory::Music), ("movie", "Videos", glib::UserDirectory::Videos)] {
            if let Some(p) = glib::user_special_dir(dir).filter(|p| *p != glib::home_dir()) { add(name, text, gio::File::for_path(p), None, None); }
        }
        add("delete", "Trash", gio::File::for_uri("trash:///"), None, None);
        add("desktop_windows", "Computer", gio::File::for_uri(COMPUTER), None, None);
        for d in drives::list() { let bar = d.bar(); if let Some(root) = d.root { add(d.icon, &d.name, root, d.mount, bar); } }
        self.targets.replace(targets);
    }

    fn go(&self, f: gio::File) {
        if f.equal(&*self.dir.borrow()) { return; }
        self.back.borrow_mut().push(self.dir.borrow().clone());
        self.forward.borrow_mut().clear();
        self.show(f);
    }
    fn step(&self, back: bool) {
        let (from, to) = if back { (&self.back, &self.forward) } else { (&self.forward, &self.back) };
        let Some(f) = from.borrow_mut().pop() else { return };
        to.borrow_mut().push(self.dir.borrow().clone());
        self.show(f);
    }
    fn parent(&self) -> Option<gio::File> { let d = self.dir.borrow(); d.parent().or_else(|| d.path().map(|_| gio::File::for_uri(COMPUTER))) }
    fn up(&self) { if let Some(p) = self.parent() { self.go(p); } }
    fn in_trash(&self) -> bool { self.dir.borrow().has_uri_scheme("trash") }

    fn show(&self, f: gio::File) {
        self.dir.replace(f.clone());
        self.search.set_text("");
        // The drives are not a folder.
        self.list.set_file(if is_computer(&f) { None } else { Some(&f) });
        self.views.set_visible_child_name(if is_computer(&f) { "drives" } else if self.size.get() == 0 { "list" } else { "grid" });
        if is_computer(&f) { self.fill_drives(); }
        self.nav[0].set_sensitive(!self.back.borrow().is_empty());
        self.nav[1].set_sensitive(!self.forward.borrow().is_empty());
        self.nav[2].set_sensitive(self.parent().is_some());
        clear_box(&self.crumbs);
        let mut chain = vec![f.clone()];
        while let Some(p) = chain.last().and_then(|f| f.parent()) { chain.push(p); }
        let home = gio::File::for_path(glib::home_dir());
        // Under the home folder, start the trail there.
        if let Some(i) = chain.iter().position(|c| c.equal(&home)) { chain.truncate(i + 1); }
        for (i, c) in chain.iter().rev().enumerate() {
            let text = if c.equal(&home) { "~".into() } else { c.basename().map(|b| b.to_string_lossy().into_owned()).unwrap_or_default() };
            let text = if c.has_uri_scheme("trash") && c.parent().is_none() { "Trash".into() } else if is_computer(c) { "Computer".into() } else { text };
            if i > 0 { self.crumbs.append(&label("›", &["mono", "muted"])); }
            let b = button(&text, &["flat", "mono"]);
            b.connect_clicked(glib::clone!(#[strong] c, #[weak(rename_to = win)] self.win, move |_| { let _ = gtk::prelude::WidgetExt::activate_action(&win, "win.go", Some(&c.uri().to_variant())); }));
            self.crumbs.append(&b);
        }
        self.win.set_title(Some(&if is_computer(&f) { "Computer — Files".into() } else { format!("{} — Files", chain[0].basename().map(|b| b.to_string_lossy().into_owned()).unwrap_or_default()) }));
        self.update_status();
        self.update_preview();
    }

    fn edit_path(&self) {
        let f = self.dir.borrow();
        self.path.set_text(&f.path().map_or_else(|| f.uri().into(), |p| p.to_string_lossy().into_owned()));
        self.path_stack.set_visible_child_name("edit");
        self.path.grab_focus();
    }

    fn selected(&self) -> Vec<gio::FileInfo> {
        let s = self.selection.selection();
        (0..s.size()).filter_map(|n| self.selection.item(s.nth(n as u32))).map(|o| info_of(&o)).collect()
    }
    fn selected_files(&self) -> Vec<gio::File> { self.selected().iter().map(file_of).collect() }

    fn update_status(&self) {
        let sel = self.selected();
        let total: u64 = sel.iter().filter(|i| !is_dir(i)).map(|i| i.size() as u64).sum();
        if is_computer(&self.dir.borrow()) { return self.status.set_text(""); }
        self.status.set_text(&if sel.is_empty() { format!("{} items", self.selection.n_items()) } else { format!("{} selected · {}", sel.len(), bytes(total)) });
    }

    fn activate(self: &Rc<Self>, n: u32) { if let Some(o) = self.selection.item(n) { self.open(&info_of(&o)); } }
    fn open(self: &Rc<Self>, i: &gio::FileInfo) {
        let f = file_of(i);
        if is_dir(i) { return self.go(f); }
        if self.in_trash() { return; }
        if let Some(p) = f.path().filter(|p| ops::is_archive(p)) { return self.unpack(Some(p)); }
        if let Err(e) = gio::AppInfo::launch_default_for_uri(&f.uri(), gio::AppLaunchContext::NONE) { alert(Some(self.win.upcast_ref()), "No app can open this file", e.message()); }
    }

    fn shortcut(self: &Rc<Self>, key: gdk::Key, mods: gdk::ModifierType) -> bool {
        use gdk::Key as K;
        let (ctrl, alt, shift) = (mods.contains(gdk::ModifierType::CONTROL_MASK), mods.contains(gdk::ModifierType::ALT_MASK), mods.contains(gdk::ModifierType::SHIFT_MASK));
        // Leave editing keys to a focused text field.
        let typing = gtk::prelude::GtkWindowExt::focus(&self.win).is_some_and(|w| w.is::<gtk::Text>());
        match key.to_lower() {
            K::Left if alt => self.step(true),
            K::Right if alt => self.step(false),
            K::Up if alt => self.up(),
            K::l if ctrl => self.edit_path(),
            K::f if ctrl => { self.search.grab_focus(); }
            K::h if ctrl => { self.hidden.set(!self.hidden.get()); self.filter.changed(gtk::FilterChange::Different); self.update_status(); }
            K::Escape if self.path_stack.visible_child_name().as_deref() == Some("edit") => self.path_stack.set_visible_child_name("crumbs"),
            _ if typing => return false,
            K::BackSpace => self.step(true),
            K::c if ctrl => self.copy(false),
            K::x if ctrl => self.copy(true),
            K::v if ctrl => self.paste(),
            K::n if ctrl && shift => self.new_item(true),
            K::F2 => self.rename(),
            K::F3 => self.toggle_preview(),
            K::F5 => { let f = self.dir.borrow().clone(); self.list.set_file(gio::File::NONE); self.list.set_file(Some(&f)); }
            K::Delete if shift || self.in_trash() => self.delete(),
            K::Delete => self.trash(),
            _ => return false,
        }
        true
    }

    fn copy(&self, cut: bool) {
        let files = self.selected_files();
        if files.is_empty() { return; }
        // The GNOME format carries cut or copy; the plain list is for every other app.
        let uris: Vec<String> = files.iter().map(|f| f.uri().into()).collect();
        let text = format!("{}\n{}", if cut { "cut" } else { "copy" }, uris.join("\n"));
        let provider = gdk::ContentProvider::new_union(&[gdk::ContentProvider::for_bytes("x-special/gnome-copied-files", &glib::Bytes::from_owned(text.into_bytes())), gdk::ContentProvider::for_value(&gdk::FileList::from_array(&files).to_value())]);
        if let Err(e) = self.win.clipboard().set_content(Some(&provider)) { eprintln!("clipboard: {e}"); }
    }

    fn paste(self: &Rc<Self>) {
        let this = self.clone();
        self.win.clipboard().read_async(&["x-special/gnome-copied-files"], glib::Priority::DEFAULT, gio::Cancellable::NONE, move |r| match r {
            Ok((stream, _)) => stream.read_bytes_async(1 << 20, glib::Priority::DEFAULT, gio::Cancellable::NONE, move |r| if let Ok(b) = r {
                let text = String::from_utf8_lossy(&b).into_owned();
                let mut lines = text.lines();
                let cut = lines.next() == Some("cut");
                this.transfer(lines.filter(|l| !l.is_empty()).map(gio::File::for_uri).collect(), cut);
                if cut { let _ = this.win.clipboard().set_content(gdk::ContentProvider::NONE); }
            }),
            Err(_) => this.win.clone().clipboard().read_value_async(gdk::FileList::static_type(), glib::Priority::DEFAULT, gio::Cancellable::NONE, move |r| if let Ok(l) = r.map_err(drop).and_then(|v| v.get::<gdk::FileList>().map_err(drop)) { this.transfer(l.files(), false); }),
        });
    }

    fn transfer(self: &Rc<Self>, files: Vec<gio::File>, moving: bool) { let dir = self.dir.borrow().clone(); self.transfer_to(&dir, files, moving); }
    fn transfer_to(self: &Rc<Self>, dir: &gio::File, files: Vec<gio::File>, moving: bool) {
        let Some(target) = dir.path() else { return alert(Some(self.win.upcast_ref()), "Items cannot be placed here", "Choose a normal folder.") };
        let sources: Vec<PathBuf> = files.iter().filter_map(|f| f.path()).collect();
        if sources.is_empty() { return; }
        let clashes = if moving { ops::clashes(&sources, &target) } else { sources.iter().filter(|s| s.parent() != Some(&target)).filter(|s| s.file_name().is_some_and(|n| target.join(n).exists())).count() };
        let this = self.clone();
        let run = move |clash: ops::Clash| { let (s, t) = (sources.clone(), target.clone()); this.work(move || ops::transfer(&s, &t, moving, clash)); };
        if clashes == 0 { return run(ops::Clash::KeepBoth); }
        dialog(Some(self.win.upcast_ref()), "Replace files", &format!("{clashes} item(s) already exist here"), "Replaced items are moved to the trash.", None, &[("Cancel", ""), ("Replace", "destructive"), ("Keep both", "suggested")], move |i| match i {
            Some(1) => run(ops::Clash::Replace), Some(2) => run(ops::Clash::KeepBoth), _ => {}
        });
    }

    /// Run file work on a thread with the progress bar showing.
    /// Unpack next to the archive and show the result.
    fn unpack(self: &Rc<Self>, archive: Option<PathBuf>) {
        let Some(p) = archive else { return };
        let this = self.clone();
        self.work_then(move || ops::extract(&p, p.parent().unwrap_or(std::path::Path::new("/"))), move |out| this.go(gio::File::for_path(out)));
    }
    fn work(self: &Rc<Self>, f: impl FnOnce() -> Result<(), String> + Send + 'static) { self.work_then(f, |_| {}); }
    fn work_then<T: Send + 'static>(self: &Rc<Self>, f: impl FnOnce() -> Result<T, String> + Send + 'static, then: impl FnOnce(T) + 'static) {
        self.busy.set_visible(true);
        let tick = glib::timeout_add_local(std::time::Duration::from_millis(80), glib::clone!(#[weak(rename_to = b)] self.busy, #[upgrade_or] glib::ControlFlow::Break, move || { b.pulse(); glib::ControlFlow::Continue }));
        let this = self.clone();
        background(f, move |r| { tick.remove(); this.busy.set_visible(false); this.fill_places(); match r { Ok(v) => then(v), Err(e) => { alert(Some(this.win.upcast_ref()), "That did not finish", &e); } } });
    }

    fn rename(self: &Rc<Self>) {
        let Some(i) = self.selected().into_iter().next() else { return };
        let (f, win) = (file_of(&i), self.win.clone());
        prompt(Some(self.win.upcast_ref()), "Rename", &i.display_name(), "Rename", move |name| if let Err(e) = f.set_display_name(&name, gio::Cancellable::NONE) { alert(Some(win.upcast_ref()), "Could not rename", e.message()); });
    }
    fn new_item(self: &Rc<Self>, folder: bool) {
        let Some(dir) = self.dir.borrow().path() else { return };
        let win = self.win.clone();
        prompt(Some(self.win.upcast_ref()), if folder { "New folder" } else { "New file" }, if folder { "New folder" } else { "Untitled.txt" }, "Create", move |name| {
            let r = if name.contains('/') { Err(std::io::Error::other("Names cannot contain /")) } else if folder { std::fs::create_dir(dir.join(&name)) } else { std::fs::File::create_new(dir.join(&name)).map(drop) };
            if let Err(e) = r { alert(Some(win.upcast_ref()), "Could not create it", &e.to_string()); }
        });
    }
    fn trash(self: &Rc<Self>) {
        let files = self.selected_files();
        let failed: Vec<String> = files.iter().filter_map(|f| f.trash(gio::Cancellable::NONE).err().map(|e| e.message().to_string())).collect();
        if let Some(e) = failed.first() { alert(Some(self.win.upcast_ref()), "Some items were not moved to the trash", e); }
    }
    fn delete(self: &Rc<Self>) {
        let files = self.selected_files();
        if files.is_empty() { return; }
        let uris: Vec<String> = files.iter().map(|f| f.uri().into()).collect();
        let this = self.clone();
        confirm(Some(self.win.upcast_ref()), &format!("Delete {} item(s) permanently?", uris.len()), "This cannot be undone.", "Delete", move || { let u = uris.clone(); this.work(move || ops::delete(&u)); });
    }

    fn menu(self: &Rc<Self>, over: &gtk::Widget, x: f64, y: f64) {
        let sel = self.selected();
        let items = vbox!(0;);
        let pop = gtk::Popover::builder().child(&items).has_arrow(false).halign(gtk::Align::Start).build();
        pop.set_parent(over);
        pop.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
        pop.connect_closed(|p| { let p = p.clone(); glib::idle_add_local_once(move || p.unparent()); });
        let add = |text: &str, run: Box<dyn Fn(&Rc<Self>)>| {
            let b = gtk::Button::builder().child(&label(text, &[])).css_classes(["flat"]).build();
            b.connect_clicked(glib::clone!(#[strong(rename_to = this)] self, #[weak] pop, move |_| { pop.popdown(); run(&this); }));
            items.append(&b);
        };
        let dir = self.dir.borrow().path();
        if self.in_trash() {
            if !sel.is_empty() { add("Restore", Box::new(|t| { let list: Vec<_> = t.selected().iter().filter_map(|i| Some((file_of(i).uri().to_string(), i.attribute_byte_string("trash::orig-path")?.to_string()))).collect(); t.work(move || ops::restore(&list)); })); }
            if !sel.is_empty() { add("Delete permanently", Box::new(|t| t.delete())); }
            add("Empty trash", Box::new(|t| { t.selection.select_all(); t.delete(); }));
        } else if let Some(first) = sel.first() {
            let (f, one, folder) = (file_of(first), sel.len() == 1, is_dir(first));
            let i = first.clone();
            add("Open", Box::new(move |t| t.open(&i)));
            if one && !folder {
                let (g, kind) = (f.clone(), first.content_type().unwrap_or_default().to_string());
                add("Open with…", Box::new(move |t| t.open_with(&g, &kind)));
                let g = f.clone();
                add("Open with Notepad", Box::new(move |_| launch(&["breteus-notepad", &g.uri()])));
            }
            if one && folder && let Some(p) = f.path() { add("Open in Terminal", Box::new(move |_| launch(&["breteus-terminal", "--working-directory", &p.to_string_lossy()]))); }
            add("Cut", Box::new(|t| t.copy(true)));
            add("Copy", Box::new(|t| t.copy(false)));
            if one { add("Rename", Box::new(|t| t.rename())); }
            if one && !folder && let (Some(p), Some(d)) = (f.path(), dir.clone()) && ops::is_archive(&p) { add("Extract here", Box::new(move |t| { let (p, d) = (p.clone(), d.clone()); t.work(move || ops::extract(&p, &d).map(drop)); })); }
            if let Some(d) = dir.clone() { add("Compress to ZIP", Box::new(move |t| { let (s, d) = (t.selected_files().iter().filter_map(|f| f.path()).collect::<Vec<_>>(), d.clone()); t.work(move || ops::compress(&s, &d)); })); }
            add("Move to trash", Box::new(|t| t.trash()));
            add("Delete permanently", Box::new(|t| t.delete()));
            if one { let i = first.clone(); add("Properties", Box::new(move |t| t.properties(&i))); }
        } else {
            add("New folder", Box::new(|t| t.new_item(true)));
            add("New file", Box::new(|t| t.new_item(false)));
            add("Paste", Box::new(|t| t.paste()));
            if let Some(d) = dir { add("Open in Terminal", Box::new(move |_| launch(&["breteus-terminal", "--working-directory", &d.to_string_lossy()]))); }
        }
        pop.popup();
    }

    fn open_with(&self, f: &gio::File, kind: &str) {
        let list = gtk::ListBox::new();
        let mut apps = gio::AppInfo::all_for_type(kind);
        for a in gio::AppInfo::all() { if a.should_show() && a.supports_uris() && !apps.iter().any(|b| b.equal(&a)) { apps.push(a); } }
        for a in &apps { list.append(&hbox!(8; { let i = a.icon().map(|i| gtk::Image::from_gicon(&i)).unwrap_or_else(|| icon("apps", 20)); i.set_pixel_size(20); i }, label(&a.display_name(), &[]))); }
        list.select_row(list.row_at_index(0).as_ref());
        let always = gtk::CheckButton::with_label("Always use this app for this type");
        let sc = scrolled(&list);
        sc.set_size_request(-1, 240);
        let extra = vbox!(8; sc, always);
        let (f, kind) = (f.clone(), kind.to_string());
        dialog(Some(self.win.upcast_ref()), "Open with", "Choose an app", &kind.clone(), Some(extra.upcast_ref()), &[("Cancel", ""), ("Open", "suggested")], move |i| {
            let Some(app) = list.selected_row().filter(|_| i == Some(1)).and_then(|r| apps.get(r.index() as usize)) else { return };
            if always.is_active() && let Err(e) = app.set_as_default_for_type(&kind) { eprintln!("default app: {e}"); }
            if let Err(e) = app.launch(std::slice::from_ref(&f), gio::AppLaunchContext::NONE) { alert(None, "The app did not start", e.message()); }
        });
    }

    fn properties(&self, i: &gio::FileInfo) {
        let f = file_of(i);
        let mode = i.attribute_uint32("unix::mode");
        let size = label(&if is_dir(i) { "Calculating…".into() } else { format!("{} ({} bytes)", bytes(i.size() as u64), i.size()) }, &["mono"]);
        let grid = gtk::Grid::builder().column_spacing(16).row_spacing(6).build();
        let kind = i.content_type().map(|t| gio::content_type_get_description(&t).to_string()).unwrap_or_default();
        let date = i.modification_date_time().and_then(|t| t.to_local().ok()).and_then(|t| t.format("%Y-%m-%d %H:%M").ok()).unwrap_or_default();
        for (n, (k, v)) in [("Type", kind.as_str()), ("Location", &f.parent().and_then(|p| p.path()).unwrap_or_default().to_string_lossy()), ("Modified", &date)].into_iter().enumerate() {
            grid.attach(&label(k, &["mono", "muted"]), 0, n as i32, 1, 1);
            grid.attach(&wrapped(v, &["mono"]), 1, n as i32, 1, 1);
        }
        grid.attach(&label("Size", &["mono", "muted"]), 0, 3, 1, 1);
        grid.attach(&size, 1, 3, 1, 1);
        let mut boxes = Vec::new();
        for (r, who) in ["Owner", "Group", "Others"].iter().enumerate() {
            let line = hbox!(12;);
            for (c, what) in ["Read", "Write", "Execute"].iter().enumerate() {
                let bit = 1u32 << (8 - r * 3 - c);
                let b = gtk::CheckButton::builder().label(*what).active(mode & bit != 0).build();
                line.append(&b);
                boxes.push((bit, b));
            }
            grid.attach(&label(who, &["mono", "muted"]), 0, 4 + r as i32, 1, 1);
            grid.attach(&line, 1, 4 + r as i32, 1, 1);
        }
        if is_dir(i) && let Some(p) = f.path() { background(move || ops::size(&p), move |(b, n)| size.set_text(&format!("{} in {n} files", bytes(b)))); }
        let win = self.win.clone();
        dialog(Some(self.win.upcast_ref()), "Properties", &i.display_name(), "", Some(grid.upcast_ref()), &[("Cancel", ""), ("Apply", "suggested")], move |b| {
            let new = boxes.iter().fold(mode, |m, (bit, b)| if b.is_active() { m | bit } else { m & !bit });
            if b == Some(1) && new != mode && let Err(e) = f.set_attribute_uint32("unix::mode", new, gio::FileQueryInfoFlags::NONE, gio::Cancellable::NONE) { alert(Some(win.upcast_ref()), "Permissions were not changed", e.message()); }
        });
    }

    fn toggle_preview(&self) { self.preview_on.set(!self.preview_on.get()); self.update_preview(); }
    fn update_preview(&self) {
        let sel = self.selected();
        let show = self.preview_on.get() && sel.len() == 1;
        self.preview.set_visible(show);
        if !show { return; }
        clear_box(&self.preview);
        let i = &sel[0];
        let kind = i.content_type().unwrap_or_default();
        if kind.starts_with("image/") { self.preview.append(&thumbnail(i, 224)); }
        else if gio::content_type_is_a(&kind, "text/plain") && let Some(p) = file_of(i).path() {
            let mut head = vec![0u8; 4096];
            let n = std::fs::File::open(p).and_then(|mut f| std::io::Read::read(&mut f, &mut head)).unwrap_or(0);
            let text = wrapped(&String::from_utf8_lossy(&head[..n]), &["mono"]);
            text.set_yalign(0.0);
            self.preview.append(&scrolled(&text));
        } else { self.preview.append(&image(i, 64)); }
        self.preview.append(&wrapped(&i.display_name(), &["title"]));
        self.preview.append(&label(&bytes(i.size() as u64), &["mono", "muted"]));
    }
}

/// Image files show themselves, scaled on a worker thread; everything else shows its icon.
fn thumbnail(i: &gio::FileInfo, size: i32) -> gtk::Widget {
    let holder = gtk::Box::builder().halign(gtk::Align::Center).height_request(size).build();
    holder.append(&image(i, size.min(48)));
    if i.content_type().is_some_and(|t| t.starts_with("image/")) && i.size() < 40 << 20 && let Some(p) = file_of(i).path() {
        background(move || {
            let b = gtk::gdk_pixbuf::Pixbuf::from_file_at_scale(p, size, size, true).ok()?;
            Some((b.read_pixel_bytes(), b.has_alpha(), b.width(), b.height(), b.rowstride()))
        }, glib::clone!(#[weak] holder, move |r| if let Some((data, alpha, w, h, stride)) = r {
            let t = gdk::MemoryTexture::new(w, h, if alpha { gdk::MemoryFormat::R8g8b8a8 } else { gdk::MemoryFormat::R8g8b8 }, &data, stride as usize);
            clear_box(&holder);
            holder.append(&gtk::Picture::builder().paintable(&t).can_shrink(true).width_request(w).height_request(h).valign(gtk::Align::Center).build());
        }));
    }
    holder.upcast()
}

/// What the mouse does with one item: point, drag, drop, right and middle click.
fn mouse(w: &gtk::Widget, i: &gio::FileInfo, item: &gtk::ListItem, selection: &gtk::MultiSelection, me: &Me) {
    let f = file_of(i);
    let kind = i.content_type().map(|t| gio::content_type_get_description(&t).to_string()).unwrap_or_default();
    let date = i.modification_date_time().and_then(|t| t.to_local().ok()).and_then(|t| t.format("%Y-%m-%d %H:%M").ok()).unwrap_or_default();
    w.set_tooltip_text(Some(&format!("{}\n{kind}{}\nModified {date}", i.display_name(), if is_dir(i) { String::new() } else { format!(" · {}", bytes(i.size() as u64)) })));

    let source = gtk::DragSource::builder().actions(gdk::DragAction::COPY | gdk::DragAction::MOVE).build();
    source.connect_prepare(glib::clone!(#[strong] f, #[weak] selection, #[weak] item, #[upgrade_or] None, move |source, _, _| {
        // The compositor keeps the keyboard to itself during a drag, so Ctrl counts when it starts.
        source.set_actions(if source.current_event_state().contains(gdk::ModifierType::CONTROL_MASK) { gdk::DragAction::COPY } else { gdk::DragAction::COPY | gdk::DragAction::MOVE });
        // One item of a selection takes the whole selection along.
        let marked = selection.selection();
        let files: Vec<gio::File> = if selection.is_selected(item.position()) { (0..marked.size()).filter_map(|n| selection.item(marked.nth(n as u32))).map(|o| file_of(&info_of(&o))).collect() } else { vec![f.clone()] };
        Some(gdk::ContentProvider::for_value(&gdk::FileList::from_array(&files).to_value()))
    }));
    w.add_controller(source);
    let right = gtk::GestureClick::builder().button(3).build();
    right.connect_pressed(glib::clone!(#[weak] selection, #[weak] item, move |_, _, _, _| if !selection.is_selected(item.position()) { selection.select_item(item.position(), true); }));
    w.add_controller(right);
    if !is_dir(i) { return; }
    let middle = gtk::GestureClick::builder().button(2).build();
    middle.connect_pressed(glib::clone!(#[strong] f, move |_, _, _, _| launch(&["breteus-files", &f.uri()])));
    w.add_controller(middle);
    w.add_css_class("drop");
    drop_target(w, me, move |_| f.clone());
}

/// Copy or move dropped files, as Windows decides it: Ctrl copies, otherwise files move within a drive and are copied between drives.
fn drop_target(w: &gtk::Widget, me: &Me, folder: impl Fn(&Rc<Files>) -> gio::File + 'static) {
    let target = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY | gdk::DragAction::MOVE);
    // Asking for a move leaves both open until the drop; otherwise only copying would remain of what the source offers.
    let wish = |_: &gtk::DropTarget, _: f64, _: f64| gdk::DragAction::MOVE;
    target.connect_enter(wish);
    target.connect_motion(wish);
    target.connect_drop(glib::clone!(#[strong] me, move |d, value, _, _| {
        let (Some(this), Ok(list)) = (me.get().and_then(Weak::upgrade), value.get::<gdk::FileList>()) else { return false };
        let dir = folder(&this);
        // Dropping items back into their own folder, or a folder on itself, does nothing.
        let files: Vec<_> = list.files().into_iter().filter(|f| !f.equal(&dir) && !f.parent().is_some_and(|p| p.equal(&dir))).collect();
        if files.is_empty() { return true; }
        if dir.has_uri_scheme("trash") {
            for f in files { if let Err(e) = f.trash(gio::Cancellable::NONE) { alert(Some(this.win.upcast_ref()), "Not moved to the trash", e.message()); break; } }
            return true;
        }
        let drive = |f: &gio::File| f.query_info("id::filesystem", gio::FileQueryInfoFlags::NONE, gio::Cancellable::NONE).ok().and_then(|i| i.attribute_string("id::filesystem"));
        let copy_only = d.current_drop().is_some_and(|d| !d.actions().contains(gdk::DragAction::MOVE));
        let moving = !copy_only && drive(&files[0]) == drive(&dir);
        this.transfer_to(&dir, files, moving);
        true
    }));
    w.add_controller(target);
}

/// Case-insensitive order with numbers compared by value: `file2` before `file10`.
fn natural(a: &str, b: &str) -> std::cmp::Ordering {
    let key = |s: &str| { let mut out = Vec::new(); let mut n = String::new(); for c in s.to_lowercase().chars().chain([' ']) { if c.is_ascii_digit() { n.push(c) } else { if !n.is_empty() { let t = n.trim_start_matches('0'); out.push((0, t.len(), t.to_string())); n.clear(); } out.push((1, 0, c.to_string())); } } out };
    key(a).cmp(&key(b)).then_with(|| a.cmp(b))
}

#[cfg(test)]
mod tests {
    #[test]
    fn natural_order() {
        let mut v = ["file10", "File2", "file1", "a", "file002b"];
        v.sort_by(|a, b| super::natural(a, b));
        assert_eq!(v, ["a", "file1", "File2", "file002b", "file10"]);
    }
}
