//! Notepad: tabbed text and code editor with crash recovery.
mod document;

use breteus_ui::{gtk, gtk::{gdk, gio, glib, prelude::*}, *};
use breteus_ui::encoding::Encoding;
use document::{Document, Ending};
use sourceview5 as sv;
use std::{cell::{Cell, RefCell}, path::PathBuf, rc::Rc, time::Duration};
use sv::prelude::*;

struct Tab { page: gtk::ScrolledWindow, view: sv::View, buffer: sv::Buffer, title: gtk::Label, path: RefCell<Option<PathBuf>>, ending: Cell<Ending>, encoding: Cell<Encoding>, backup: PathBuf }

struct Editor { win: gtk::ApplicationWindow, tabs: gtk::Notebook, open: RefCell<Vec<Rc<Tab>>>, status: gtk::Label, css: gtk::CssProvider, zoom: Cell<f64>, wrap: Cell<bool>, numbers: Cell<bool>,
    find: gtk::Revealer, needle: gtk::SearchEntry, replacement: gtk::Entry, regex: gtk::CheckButton, case: gtk::CheckButton, matches: gtk::Label }

fn main() -> glib::ExitCode {
    let app = application("org.breteus.Notepad", gio::ApplicationFlags::HANDLES_OPEN);
    app.set_accels_for_action("win.quit", &["<Ctrl>q"]);
    app.connect_startup(|_| sv::init());
    let editor: Rc<RefCell<Option<Rc<Editor>>>> = Rc::default();
    let get = move |app: &gtk::Application| {
        let mut slot = editor.borrow_mut();
        if slot.as_ref().is_none_or(|e| e.win.application().is_none()) { *slot = Some(Editor::new(app)); }
        slot.clone().expect("just set")
    };
    let g = get.clone();
    app.connect_activate(move |app| { let e = g(app); if e.open.borrow().is_empty() { e.add(None, ""); } e.win.present(); });
    app.connect_open(move |app, files, _| {
        let e = get(app);
        for f in files { if let Some(p) = f.path() { e.load(p); } }
        if e.open.borrow().is_empty() { e.add(None, ""); }
        e.win.present();
    });
    app.run()
}

fn backups() -> PathBuf { glib::user_data_dir().join("breteus/notepad") }

/// Colours from the `desktop_workspace` reference: keywords accent, types info, strings success.
fn scheme(accent: &str) -> Option<sv::StyleScheme> {
    use breteus_theme as t;
    let ink = t::accent_ink(accent);
    let mut xml = format!("<?xml version=\"1.0\"?><style-scheme id=\"breteus\" name=\"Breteus\" version=\"1.0\">\
<style name=\"text\" foreground=\"{}\" background=\"{}\"/><style name=\"selection\" foreground=\"{}\" background=\"{accent}\"/><style name=\"cursor\" foreground=\"{accent}\"/>\
<style name=\"line-numbers\" foreground=\"{}\" background=\"{}\"/><style name=\"current-line-number\" foreground=\"{ink}\"/>\
<style name=\"search-match\" foreground=\"{}\" background=\"{}\"/><style name=\"bracket-match\" foreground=\"{ink}\" bold=\"true\"/>",
        t::ON_SURFACE, t::PRIMARY, t::on_accent(accent), t::OUTLINE, t::PRIMARY, t::ON_PRIMARY, t::mix(t::PRIMARY, accent, 0.4));
    for (name, color) in [("keyword", ink.as_str()), ("statement", &ink), ("preprocessor", &ink), ("type", t::TERTIARY), ("identifier", t::TERTIARY), ("function", t::TERTIARY),
        ("string", t::SUCCESS), ("constant", t::SUCCESS), ("special-char", t::SUCCESS), ("comment", t::ON_SURFACE_VARIANT), ("error", t::ERROR)] {
        xml += &format!("<style name=\"def:{name}\" foreground=\"{color}\"/>");
    }
    xml += &format!("<style name=\"def:heading\" foreground=\"{ink}\" bold=\"true\"/><style name=\"def:link-destination\" foreground=\"{}\" underline=\"single\"/><style name=\"def:emphasis\" italic=\"true\"/><style name=\"def:strong-emphasis\" bold=\"true\"/></style-scheme>", t::TERTIARY);
    let dir = glib::user_cache_dir().join("breteus/styles");
    breteus_config::write_atomic(&dir.join("breteus.xml"), xml.as_bytes()).map_err(|e| eprintln!("style scheme: {e}")).ok()?;
    let manager = sv::StyleSchemeManager::default();
    let dir = dir.to_string_lossy().into_owned();
    if !manager.search_path().iter().any(|p| *p == dir) { manager.prepend_search_path(&dir); }
    manager.force_rescan();
    manager.scheme("breteus")
}

impl Editor {
    fn new(app: &gtk::Application) -> Rc<Self> {
        let win = gtk::ApplicationWindow::builder().application(app).title("Notepad").default_width(900).default_height(620).build();
        let tabs = gtk::Notebook::builder().scrollable(true).show_border(false).vexpand(true).build();
        let bar = hbox!(4;);
        for (name, tip, action) in [("add", "New tab (Ctrl+T)", "win.new"), ("folder_open", "Open (Ctrl+O)", "win.open"), ("save", "Save (Ctrl+S)", "win.save"),
            ("undo", "Undo (Ctrl+Z)", "win.undo"), ("redo", "Redo (Ctrl+Shift+Z)", "win.redo"), ("search", "Find and replace (Ctrl+F)", "win.find")] {
            let b = icon_button(name, tip);
            b.set_action_name(Some(action));
            bar.append(&b);
        }
        bar.append(&spacer());
        for (text, action) in [("Wrap", "win.wrap"), ("Lines", "win.numbers")] {
            bar.append(&gtk::ToggleButton::builder().label(text).action_name(action).valign(gtk::Align::Center).build());
        }
        let menu = gio::Menu::new();
        for (l, a) in [("Save as…", "win.save-as"), ("Use LF line endings", "win.lf"), ("Use CRLF line endings", "win.crlf"), ("Save as UTF-8", "win.utf8"), ("Zoom in", "win.zoom-in"), ("Zoom out", "win.zoom-out"), ("Reset zoom", "win.zoom-reset")] { menu.append(Some(l), Some(a)); }
        bar.append(&gtk::MenuButton::builder().menu_model(&menu).label("More").valign(gtk::Align::Center).build());
        bar.add_css_class("toolbar");

        let needle = gtk::SearchEntry::builder().placeholder_text("Find").hexpand(true).build();
        let replacement = gtk::Entry::builder().placeholder_text("Replace with").hexpand(true).build();
        let (regex, case) = (gtk::CheckButton::with_label("Regex"), gtk::CheckButton::with_label("Match case"));
        let matches = label("", &["mono", "muted"]);
        let (prev, next) = (icon_button("arrow_upward", "Previous match (Shift+Enter)"), icon_button("arrow_forward", "Next match (Enter)"));
        let (one, all) = (button("Replace", &[]), button("Replace all", &[]));
        let row = hbox!(8; needle, matches, prev, next, replacement, one, all, regex, case);
        row.add_css_class("toolbar");
        let find = gtk::Revealer::builder().child(&row).transition_duration(120).build();
        let status = label("", &["mono"]);
        status.add_css_class("statusbar");
        win.set_child(Some(&vbox!(0; bar, find, tabs, status)));

        let css = gtk::CssProvider::new();
        gtk::style_context_add_provider_for_display(&gdk::Display::default().expect("no display"), &css, gtk::STYLE_PROVIDER_PRIORITY_USER + 1);
        let this = Rc::new(Self { win, tabs, open: RefCell::default(), status, css, zoom: Cell::new(1.0), wrap: Cell::new(true), numbers: Cell::new(true), find, needle, replacement, regex, case, matches });

        this.actions(app);
        this.needle.connect_search_changed(glib::clone!(#[weak] this, move |_| this.search(true, false)));
        for c in [&this.regex, &this.case] { c.connect_toggled(glib::clone!(#[weak] this, move |_| this.search(true, false))); }
        this.needle.connect_activate(glib::clone!(#[weak] this, move |_| this.search(true, true)));
        next.connect_clicked(glib::clone!(#[weak] this, move |_| this.search(true, true)));
        prev.connect_clicked(glib::clone!(#[weak] this, move |_| this.search(false, true)));
        one.connect_clicked(glib::clone!(#[weak] this, move |_| this.replace(false)));
        all.connect_clicked(glib::clone!(#[weak] this, move |_| this.replace(true)));
        on_key(&this.find, glib::clone!(#[weak] this, #[upgrade_or] false, move |_, key, mods| match key {
            gdk::Key::Escape => { this.find.set_reveal_child(false); if let Some(t) = this.current() { t.view.grab_focus(); } true }
            gdk::Key::Return if mods.contains(gdk::ModifierType::SHIFT_MASK) => { this.search(false, true); true }
            _ => false,
        }));
        this.tabs.connect_switch_page(glib::clone!(#[weak] this, move |_, _, _| { glib::idle_add_local_once(glib::clone!(#[weak] this, move || this.refresh())); }));
        let drop = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
        drop.set_propagation_phase(gtk::PropagationPhase::Capture);
        drop.connect_drop(glib::clone!(#[weak] this, #[upgrade_or] false, move |_, v, _, _| {
            let Ok(list) = v.get::<gdk::FileList>() else { return false };
            for f in list.files() { if let Some(p) = f.path() { this.load(p); } }
            true
        }));
        this.win.add_controller(drop);
        this.win.connect_close_request(glib::clone!(#[weak] this, #[upgrade_or] glib::Propagation::Proceed, move |_| {
            let dirty = this.open.borrow().iter().filter(|t| t.buffer.is_modified()).count();
            if dirty == 0 { return glib::Propagation::Proceed; }
            let e = this.clone();
            dialog(Some(this.win.upcast_ref()), "Unsaved changes", &format!("Close without saving {dirty} document(s)?"), "Changes will be lost.", None, &[("Discard", "destructive"), ("Keep editing", "suggested")], move |i| if i == Some(0) {
                for t in e.open.borrow().iter() { let _ = std::fs::remove_file(&t.backup); }
                e.win.destroy();
            });
            glib::Propagation::Stop
        }));
        on_config(glib::clone!(#[weak] this, move |c| {
            if let Some(s) = scheme(&c.appearance.accent) { for t in this.open.borrow().iter() { t.buffer.set_style_scheme(Some(&s)); } }
            this.apply_zoom();
        }));
        glib::timeout_add_local(Duration::from_secs(5), glib::clone!(#[weak] this, #[upgrade_or] glib::ControlFlow::Break, move || { this.write_backups(); glib::ControlFlow::Continue }));
        this.recover();
        this
    }

    fn actions(self: &Rc<Self>, app: &gtk::Application) {
        type Run = fn(&Rc<Editor>);
        let list: [(&str, &[&str], Run); 18] = [
            ("new", &["<Ctrl>t", "<Ctrl>n"], |e| { e.add(None, ""); }), ("open", &["<Ctrl>o"], |e| e.choose()), ("save", &["<Ctrl>s"], |e| if let Some(t) = e.current() { e.save(t, false) }),
            ("save-as", &["<Ctrl><Shift>s"], |e| if let Some(t) = e.current() { e.save(t, true) }), ("undo", &[], |e| if let Some(t) = e.current() { t.buffer.undo() }), ("redo", &["<Ctrl><Shift>z", "<Ctrl>y"], |e| if let Some(t) = e.current() { t.buffer.redo() }),
            ("find", &["<Ctrl>f", "<Ctrl>h"], |e| { e.find.set_reveal_child(true); e.needle.grab_focus(); e.search(true, false); }), ("close", &["<Ctrl>w"], |e| if let Some(t) = e.current() { e.close(t) }),
            ("next", &["<Ctrl>Page_Down"], |e| e.tabs.next_page()), ("prev", &["<Ctrl>Page_Up"], |e| e.tabs.prev_page()), ("quit", &[], |e| e.win.close()),
            ("zoom-in", &["<Ctrl>plus", "<Ctrl>equal"], |e| { e.zoom.set((e.zoom.get() * 1.1).min(4.0)); e.apply_zoom() }), ("zoom-out", &["<Ctrl>minus"], |e| { e.zoom.set((e.zoom.get() / 1.1).max(0.5)); e.apply_zoom() }),
            ("zoom-reset", &["<Ctrl>0"], |e| { e.zoom.set(1.0); e.apply_zoom() }), ("lf", &[], |e| e.set_ending(Ending::Lf)), ("crlf", &[], |e| e.set_ending(Ending::Crlf)), ("utf8", &[], |e| e.set_encoding(Encoding::Utf8)), ("find-next", &["F3"], |e| e.search(true, true)),
        ];
        for (name, keys, run) in list {
            let a = gio::SimpleAction::new(name, None);
            a.connect_activate(glib::clone!(#[weak(rename_to = e)] self, move |_, _| run(&e)));
            self.win.add_action(&a);
            if !keys.is_empty() { app.set_accels_for_action(&format!("win.{name}"), keys); }
        }
        for (name, on) in [("wrap", self.wrap.get()), ("numbers", self.numbers.get())] {
            let a = gio::SimpleAction::new_stateful(name, None, &on.to_variant());
            a.connect_activate(glib::clone!(#[weak(rename_to = e)] self, move |a, _| {
                let on = !a.state().and_then(|s| s.get::<bool>()).unwrap_or(false);
                a.set_state(&on.to_variant());
                if name == "wrap" { e.wrap.set(on) } else { e.numbers.set(on) }
                for t in e.open.borrow().iter() { e.view_options(&t.view); }
            }));
            self.win.add_action(&a);
        }
    }

    fn view_options(&self, v: &sv::View) {
        v.set_wrap_mode(if self.wrap.get() { gtk::WrapMode::WordChar } else { gtk::WrapMode::None });
        v.set_show_line_numbers(self.numbers.get());
    }
    fn apply_zoom(&self) {
        let c = config();
        self.css.load_from_string(&format!("textview.code {{ font-size: {:.1}px; font-family: \"{}\"; }}", 13.0 * c.appearance.text_scale * self.zoom.get(), c.appearance.mono_font));
    }
    fn set_encoding(&self, e: Encoding) { if let Some(t) = self.current() && t.encoding.replace(e) != e { t.buffer.set_modified(true); self.refresh(); } }
    fn set_ending(&self, e: Ending) { if let Some(t) = self.current() && t.ending.replace(e) != e { t.buffer.set_modified(true); self.refresh(); } }

    fn current(&self) -> Option<Rc<Tab>> {
        let page = self.tabs.nth_page(self.tabs.current_page())?;
        self.open.borrow().iter().find(|t| t.page.upcast_ref::<gtk::Widget>() == &page).cloned()
    }

    fn add(self: &Rc<Self>, path: Option<PathBuf>, text: &str) -> Rc<Tab> {
        let buffer = sv::Buffer::new(None);
        buffer.set_enable_undo(false);
        buffer.set_text(text);
        buffer.set_enable_undo(true);
        buffer.set_modified(false);
        buffer.place_cursor(&buffer.start_iter());
        let manager = sv::StyleSchemeManager::default();
        buffer.set_style_scheme(manager.scheme("breteus").as_ref());
        let view = sv::View::builder().buffer(&buffer).auto_indent(true).indent_on_tab(true).tab_width(4).insert_spaces_instead_of_tabs(true).monospace(true)
            .left_margin(8).top_margin(8).bottom_margin(8).smart_backspace(true).css_classes(["code"]).build();
        self.view_options(&view);
        let page = gtk::ScrolledWindow::builder().child(&view).build();
        let title = label("", &[]);
        let x = icon_button("close", "Close tab (Ctrl+W)");
        x.add_css_class("flat");
        let tab = Rc::new(Tab { page, view, buffer, title, path: RefCell::new(path), ending: Cell::new(Ending::Lf), encoding: Cell::default(), backup: backups().join(format!("{}.json", glib::uuid_string_random())) });
        x.connect_clicked(glib::clone!(#[weak(rename_to = e)] self, #[weak] tab, move |_| e.close(tab)));
        let n = self.tabs.append_page(&tab.page, Some(&hbox!(4; tab.title, x)));
        self.tabs.set_tab_reorderable(&tab.page, true);
        self.open.borrow_mut().push(tab.clone());
        self.highlight(&tab);
        for connect in [sv::Buffer::connect_modified_changed::<Box<dyn Fn(&sv::Buffer)>>, sv::Buffer::connect_cursor_position_notify] {
            connect(&tab.buffer, Box::new(glib::clone!(#[weak(rename_to = e)] self, move |_| e.refresh())));
        }
        self.tabs.set_current_page(Some(n));
        tab.view.grab_focus();
        self.refresh();
        tab
    }

    fn highlight(&self, tab: &Tab) {
        let path = tab.path.borrow();
        let language = path.as_ref().and_then(|p| sv::LanguageManager::default().guess_language(Some(p), None));
        tab.buffer.set_language(language.as_ref());
    }

    fn load(self: &Rc<Self>, path: PathBuf) {
        let path = path.canonicalize().unwrap_or(path);
        if let Some(t) = self.open.borrow().iter().find(|t| t.path.borrow().as_ref() == Some(&path)) { self.tabs.set_current_page(self.tabs.page_num(&t.page)); return; }
        let this = self.clone();
        let from = path.clone();
        background(move || document::read(&from), move |r| match r {
            Err(e) => alert(Some(this.win.upcast_ref()), &format!("Could not open {}", path.display()), &e),
            Ok(Document { text, ending, encoding }) => {
                // Reuse the untouched blank tab the window starts with.
                let blank = this.open.borrow().iter().find(|t| t.path.borrow().is_none() && !t.buffer.is_modified() && t.buffer.char_count() == 0).cloned();
                gtk::RecentManager::default().add_item(&gio::File::for_path(&path).uri());
                let tab = this.add(Some(path), &text);
                tab.ending.set(ending);
                tab.encoding.set(encoding);
                if let Some(b) = blank { this.remove(&b); }
                this.refresh();
            }
        });
    }

    fn choose(self: &Rc<Self>) {
        let this = self.clone();
        gtk::FileDialog::builder().title("Open file").build().open_multiple(Some(&self.win), gio::Cancellable::NONE, move |r| if let Ok(list) = r {
            for i in 0..list.n_items() { if let Some(p) = list.item(i).and_downcast::<gio::File>().and_then(|f| f.path()) { this.load(p); } }
        });
    }

    fn save(self: &Rc<Self>, tab: Rc<Tab>, ask: bool) {
        let known = tab.path.borrow().clone();
        match known.filter(|_| !ask) {
            Some(path) => {
                let (start, end) = tab.buffer.bounds();
                let text = tab.buffer.text(&start, &end, true);
                match document::write(&path, &text, tab.ending.get(), tab.encoding.get()) {
                    Ok(()) => { tab.buffer.set_modified(false); let _ = std::fs::remove_file(&tab.backup); self.refresh(); }
                    Err(e) => alert(Some(self.win.upcast_ref()), "Could not save", &format!("{}: {e}", path.display())),
                }
            }
            None => {
                let this = self.clone();
                let name = tab.path.borrow().as_ref().and_then(|p| p.file_name()).map_or("Untitled.txt".into(), |n| n.to_string_lossy().into_owned());
                gtk::FileDialog::builder().title("Save as").initial_name(name).build().save(Some(&self.win), gio::Cancellable::NONE, move |r| if let Ok(Some(p)) = r.map(|f| f.path()) {
                    tab.path.replace(Some(p));
                    this.highlight(&tab);
                    this.save(tab, false);
                });
            }
        }
    }

    fn close(self: &Rc<Self>, tab: Rc<Tab>) {
        if !tab.buffer.is_modified() { return self.remove(&tab); }
        let this = self.clone();
        dialog(Some(self.win.upcast_ref()), "Unsaved changes", "Save changes before closing?", "", None, &[("Discard", "destructive"), ("Cancel", ""), ("Save", "suggested")], move |i| match i {
            Some(0) => this.remove(&tab),
            Some(2) => this.save(tab.clone(), false),
            _ => {}
        });
    }
    fn remove(self: &Rc<Self>, tab: &Rc<Tab>) {
        let _ = std::fs::remove_file(&tab.backup);
        self.open.borrow_mut().retain(|t| !Rc::ptr_eq(t, tab));
        self.tabs.remove_page(self.tabs.page_num(&tab.page));
        if self.open.borrow().is_empty() { self.win.close(); }
    }

    fn refresh(&self) {
        for t in self.open.borrow().iter() {
            let name = t.path.borrow().as_ref().and_then(|p| p.file_name()).map_or("Untitled".into(), |n| n.to_string_lossy().into_owned());
            t.title.set_text(&if t.buffer.is_modified() { format!("● {name}") } else { name });
        }
        let Some(t) = self.current() else { return };
        self.win.set_title(Some(&format!("{} — Notepad", t.title.text())));
        let at = t.buffer.iter_at_mark(&t.buffer.get_insert());
        let language = t.buffer.language().map_or("Plain text".into(), |l| l.name());
        self.status.set_text(&format!("Ln {}, Col {}  ·  {} chars  ·  {language}  ·  {}  ·  {}", at.line() + 1, at.line_offset() + 1, t.buffer.char_count(), t.encoding.get().name(), t.ending.get().name()));
    }

    fn context(&self) -> Option<(Rc<Tab>, sv::SearchContext)> {
        let tab = self.current()?;
        // One context per buffer keeps match highlighting in step with the search box.
        let context = unsafe { tab.buffer.data::<sv::SearchContext>("search").map(|c| c.as_ref().clone()) }.unwrap_or_else(|| {
            let c = sv::SearchContext::new(&tab.buffer, None::<&sv::SearchSettings>);
            unsafe { tab.buffer.set_data("search", c.clone()) };
            c
        });
        let s = context.settings();
        s.set_regex_enabled(self.regex.is_active());
        s.set_case_sensitive(self.case.is_active());
        s.set_wrap_around(true);
        s.set_search_text(Some(&self.needle.text()));
        Some((tab, context))
    }

    /// `advance` moves past the current match; without it the match under the cursor is kept while typing.
    fn search(&self, forward: bool, advance: bool) {
        let Some((tab, context)) = self.context() else { return };
        if self.needle.text().is_empty() { self.matches.set_text(""); return; }
        if let Some(e) = context.regex_error() { self.matches.set_text(e.message()); return; }
        let (start, end) = tab.buffer.selection_bounds().unwrap_or_else(|| { let i = tab.buffer.iter_at_mark(&tab.buffer.get_insert()); (i, i) });
        let found = if forward { context.forward(if advance { &end } else { &start }) } else { context.backward(&start) };
        match found {
            Some((mut a, b, _)) => { tab.buffer.select_range(&a, &b); tab.view.scroll_to_iter(&mut a, 0.1, false, 0.0, 0.0); }
            None => { self.matches.set_text("No matches"); return; }
        }
        let n = context.occurrences_count();
        self.matches.set_text(&if n >= 0 { format!("{n} matches") } else { String::new() });
    }

    fn replace(&self, all: bool) {
        let Some((tab, context)) = self.context() else { return };
        if self.needle.text().is_empty() { return; }
        let with = self.replacement.text();
        if all {
            match context.replace_all(&with) { Ok(n) => self.matches.set_text(&format!("{n} replaced")), Err(e) => self.matches.set_text(e.message()) }
        } else if let Some((mut a, mut b)) = tab.buffer.selection_bounds() {
            // Fails when the selection is not a match; then just move to the next one.
            let _ = context.replace(&mut a, &mut b, &with);
            self.search(true, false);
        } else { self.search(true, false); }
    }

    fn write_backups(&self) {
        for t in self.open.borrow().iter().filter(|t| t.buffer.is_modified()) {
            let (start, end) = t.buffer.bounds();
            if let Err(e) = document::backup(&t.backup, t.path.borrow().as_deref(), &t.buffer.text(&start, &end, true), t.ending.get(), t.encoding.get()) { eprintln!("backup: {e}"); }
        }
    }
    /// Reopen documents left over from a crash or power loss.
    fn recover(self: &Rc<Self>) {
        for e in std::fs::read_dir(backups()).into_iter().flatten().flatten() {
            let Some((path, text, ending, encoding)) = document::restore(&e.path()) else { continue };
            let tab = self.add(path, &text);
            tab.ending.set(ending);
            tab.encoding.set(encoding);
            tab.buffer.set_modified(true);
            let _ = std::fs::remove_file(e.path());
        }
        self.write_backups();
    }
}
