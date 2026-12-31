//! The graph lab: a list of lines beside the plane, with sliders for the letters in them.
use crate::{expr::{Angle, show}, graph::{over, tools}, lab::{EXAMPLES, Meaning, understand}, pad::keep, plot::{COLOURS, Item, Plot}};
use breteus_ui::{gtk, gtk::{gdk, gio, glib, prelude::*}, *};
use serde::{Deserialize, Serialize};
use std::{cell::{Cell, RefCell}, path::PathBuf, rc::Rc, time::Duration};

#[derive(Clone, Serialize, Deserialize)]
struct Saved { text: String, colour: usize, hidden: bool, from: f64, to: f64 }

struct Line { root: gtk::Box, colour: Cell<usize>, hidden: Cell<bool>, dot: gtk::DrawingArea, entry: gtk::Entry, note: gtk::Label, offer: gtk::Box, slider: gtk::Box, scale: gtk::Scale, play: gtk::Button, limits: (gtk::Entry, gtk::Entry), quiet: Cell<bool>,
    /// Which way a playing slider runs.
    running: Cell<Option<f64>> }

struct Lab { plot: Rc<Plot>, list: gtk::Box, lines: RefCell<Vec<Rc<Line>>>, angle: Cell<Angle>, next: Cell<usize>, save: RefCell<Option<glib::SourceId>> }

fn store() -> PathBuf { glib::user_data_dir().join("breteus/graph-lab.json") }

impl Lab {
    fn add(self: &Rc<Self>, at: usize, saved: Option<Saved>) -> Rc<Line> {
        let colour = saved.as_ref().map_or_else(|| self.next.replace(self.next.get() + 1), |s| s.colour) % COLOURS.len();
        let dot = gtk::DrawingArea::builder().content_width(16).content_height(16).build();
        let show_hide = gtk::Button::builder().child(&dot).css_classes(["flat", "dot-button"]).valign(gtk::Align::Center).tooltip_text("Show or hide; right-click for another colour").focus_on_click(false).build();
        show_hide.update_property(&[gtk::accessible::Property::Label("Show or hide")]);
        let entry = gtk::Entry::builder().hexpand(true).css_classes(["mono"]).max_length(2000).build();
        entry.update_property(&[gtk::accessible::Property::Label("Expression")]);
        let remove = icon_button("close", "Remove this line");
        remove.set_focus_on_click(false);
        let note = wrapped("", &["body-sm", "muted"]);
        let scale = gtk::Scale::with_range(gtk::Orientation::Horizontal, -10.0, 10.0, 0.1);
        scale.set_hexpand(true);
        scale.update_property(&[gtk::accessible::Property::Label("Value")]);
        let play = button("Play", &["mono"]);
        let limit = |t: f64, name: &str| { let e = gtk::Entry::builder().text(show(t, 8)).width_chars(4).max_width_chars(5).css_classes(["mono"]).tooltip_text(name).build(); e.update_property(&[gtk::accessible::Property::Label(name)]); e };
        let limits = saved.as_ref().map_or((-10.0, 10.0), |s| (s.from, s.to));
        let limits = (limit(limits.0, "Smallest value"), limit(limits.1, "Largest value"));
        let slider = hbox!(6; limits.0.clone(), scale, limits.1.clone(), play);
        let offer = hbox!(6;);
        let root = vbox!(4; hbox!(6; show_hide, entry, remove), note, offer, slider);
        root.add_css_class("line");
        let line = Rc::new(Line { root, colour: Cell::new(colour), hidden: Cell::new(saved.as_ref().is_some_and(|s| s.hidden)), dot, entry, note, offer, slider, scale, play, limits, quiet: Cell::default(), running: Cell::default() });
        if let Some(s) = &saved { line.entry.set_text(&s.text); }

        line.dot.set_draw_func(glib::clone!(#[weak] line, move |_, cr, w, h| {
            let [r, g, b] = COLOURS[line.colour.get()];
            cr.set_source_rgb(r, g, b);
            cr.set_line_width(2.0);
            cr.arc(f64::from(w) / 2.0, f64::from(h) / 2.0, 6.0, 0.0, std::f64::consts::TAU);
            let _ = if line.hidden.get() { cr.stroke() } else { cr.fill() };
        }));
        show_hide.connect_clicked(glib::clone!(#[weak(rename_to = this)] self, #[weak] line, move |_| { line.hidden.set(!line.hidden.get()); this.update(); }));
        let other = gtk::GestureClick::builder().button(3).build();
        other.connect_pressed(glib::clone!(#[weak(rename_to = this)] self, #[weak] line, move |_, _, _, _| { line.colour.set((line.colour.get() + 1) % COLOURS.len()); this.update(); }));
        show_hide.add_controller(other);
        remove.connect_clicked(glib::clone!(#[weak(rename_to = this)] self, #[weak] line, move |_| this.remove(&line)));
        line.entry.connect_changed(glib::clone!(#[weak(rename_to = this)] self, move |_| this.update()));
        on_key(&line.entry, glib::clone!(#[weak(rename_to = this)] self, #[weak] line, #[upgrade_or] false, move |e, key, _| {
            let at = this.lines.borrow().iter().position(|l| Rc::ptr_eq(l, &line)).unwrap_or(0);
            let go = |i: usize| if let Some(l) = this.lines.borrow().get(i) { l.entry.grab_focus_without_selecting(); };
            match key {
                gdk::Key::Return | gdk::Key::KP_Enter => { this.add(at + 1, None).entry.grab_focus(); }
                gdk::Key::BackSpace if e.text().is_empty() && this.lines.borrow().len() > 1 => { this.remove(&line); go(at.saturating_sub(1)); }
                gdk::Key::Down => go(at + 1),
                gdk::Key::Up if at > 0 => go(at - 1),
                _ => return false,
            }
            true
        }));
        line.scale.connect_value_changed(glib::clone!(#[weak] line, move |s| if !line.quiet.get() { line.write(s.value()); }));
        for e in [&line.limits.0, &line.limits.1] { e.connect_changed(glib::clone!(#[weak(rename_to = this)] self, move |_| this.update())); }
        line.play.connect_clicked(glib::clone!(#[weak] line, move |b| {
            if line.running.take().is_some() { return b.set_label("Play"); }
            line.running.set(Some(1.0));
            b.set_label("Stop");
            // The whole way takes five seconds, there and back again.
            glib::timeout_add_local(Duration::from_millis(50), glib::clone!(#[weak] line, #[upgrade_or] glib::ControlFlow::Break, move || {
                let Some(way) = line.running.get() else { return glib::ControlFlow::Break };
                let a = line.scale.adjustment();
                let next = line.scale.value() + way * (a.upper() - a.lower()) / 100.0;
                if next >= a.upper() || next <= a.lower() { line.running.set(Some(-way)); }
                line.write(next.clamp(a.lower(), a.upper()));
                glib::ControlFlow::Continue
            }));
        }));

        let mut lines = self.lines.borrow_mut();
        let at = at.min(lines.len());
        self.list.insert_child_after(&line.root, at.checked_sub(1).map(|i| lines[i].root.clone()).as_ref());
        lines.insert(at, line.clone());
        drop(lines);
        self.update();
        // Into view, once the list has made room for it.
        glib::timeout_add_local_once(Duration::from_millis(60), glib::clone!(#[weak] line, move || if (line.entry.has_focus() || line.entry.focus_child().is_some()) && let Some(v) = line.root.ancestor(gtk::Viewport::static_type()).and_downcast::<gtk::Viewport>() { v.scroll_to(&line.root, None); }));
        line
    }

    fn remove(self: &Rc<Self>, line: &Rc<Line>) {
        line.running.set(None);
        self.lines.borrow_mut().retain(|l| !Rc::ptr_eq(l, line));
        self.list.remove(&line.root);
        if self.lines.borrow().is_empty() { self.add(0, None); }
        self.update();
    }

    fn load(self: &Rc<Self>, all: Vec<Saved>) {
        for l in self.lines.take() { l.running.set(None); self.list.remove(&l.root); }
        self.next.set(all.len());
        for s in all { self.add(usize::MAX, Some(s)); }
        self.add(usize::MAX, None);
        self.update();
    }
    fn saved(&self) -> Vec<Saved> {
        self.lines.borrow().iter().filter(|l| !l.entry.text().trim().is_empty()).map(|l| { let (from, to) = l.range(); Saved { text: l.entry.text().into(), colour: l.colour.get(), hidden: l.hidden.get(), from, to } }).collect()
    }

    fn update(self: &Rc<Self>) {
        let lines = self.lines.borrow().clone();
        let texts: Vec<String> = lines.iter().map(|l| l.entry.text().into()).collect();
        let mut items = Vec::new();
        for (line, m) in lines.iter().zip(understand(&texts, self.angle.get())) {
            let (mut note, mut error, mut slider, mut missing) = (String::new(), false, false, Vec::new());
            match m {
                Meaning::Nothing => {}
                Meaning::Draw(kind) => if !line.hidden.get() { items.push(Item { kind, colour: line.colour.get() }) },
                Meaning::Value(v) => note = format!("= {}", show(v, 10)),
                Meaning::Slider(v) => {
                    slider = true;
                    let (from, to) = line.range();
                    line.quiet.set(true);
                    line.scale.set_range(from.min(v), to.max(v));
                    let step = nice_step(to - from);
                    line.scale.set_increments(step, step * 10.0);
                    line.scale.set_value(v);
                    line.quiet.set(false);
                }
                Meaning::Missing(names) => missing = names,
                Meaning::Wrong(e) => { note = e; error = !note.is_empty(); }
            }
            line.note.set_text(&note);
            line.note.set_visible(!note.is_empty());
            line.note.set_css_classes(&["body-sm", if error { "error-text" } else { "muted" }]);
            line.slider.set_visible(slider);
            if !slider { line.running.set(None); line.play.set_label("Play"); }
            line.offer.set_visible(!missing.is_empty());
            let key = missing.join(",");
            if line.offer.widget_name() != key {
                line.offer.set_widget_name(&key);
                clear_box(&line.offer);
                line.offer.append(&label("Slider for", &["body-sm", "muted"]));
                let all = missing.clone();
                for n in missing.iter().take(6) { let n = n.clone(); let b = button(&n, &["mono"]); b.connect_clicked(glib::clone!(#[weak(rename_to = this)] self, #[weak] line, move |_| this.define(&line, std::slice::from_ref(&n)))); line.offer.append(&b); }
                if all.len() > 1 { let b = button("all", &[]); b.connect_clicked(glib::clone!(#[weak(rename_to = this)] self, #[weak] line, move |_| this.define(&line, &all))); line.offer.append(&b); }
            }
            line.dot.queue_draw();
        }
        self.plot.set(items);
        // Kept for the next time, a moment after the last change.
        if let Some(id) = self.save.take() { id.remove(); }
        self.save.replace(Some(glib::timeout_add_local_once(Duration::from_secs(1), glib::clone!(#[weak(rename_to = this)] self, move || {
            this.save.take();
            if let Err(e) = write_file(&store(), serde_json::to_string(&this.saved()).unwrap_or_default().as_bytes()) { eprintln!("graph lab not saved: {e}"); }
        }))));
    }

    fn define(self: &Rc<Self>, below: &Rc<Line>, names: &[String]) {
        for n in names {
            let at = self.lines.borrow().iter().position(|l| Rc::ptr_eq(l, below)).unwrap_or(0);
            self.add(at + 1, Some(Saved { text: format!("{n} = 1"), colour: self.next.replace(self.next.get() + 1), hidden: false, from: -10.0, to: 10.0 }));
        }
    }
}

fn nice_step(range: f64) -> f64 { let r = (range.abs() / 200.0).max(1e-9); 10f64.powf(r.log10().round()) }

impl Line {
    fn range(&self) -> (f64, f64) {
        let read = |e: &gtk::Entry, other: f64| crate::expr::Scope::new(Angle::Rad).value(&e.text()).ok().filter(|v| v.is_finite()).unwrap_or(other);
        let (a, b) = (read(&self.limits.0, -10.0), read(&self.limits.1, 10.0));
        if a < b { (a, b) } else { (a, a + 1.0) }
    }
    /// A new value from the slider: it goes into the line, and everything else follows from there.
    fn write(&self, v: f64) {
        let (from, to) = self.range();
        let step = nice_step(to - from);
        let text = self.entry.text();
        let Some((name, _)) = text.split_once('=') else { return };
        self.entry.set_text(&format!("{} = {}", name.trim(), show((v / step).round() * step, 10)));
    }
}

fn examples() -> Vec<Vec<Saved>> { EXAMPLES.iter().map(|(_, lines)| lines.iter().enumerate().map(|(i, t)| Saved { text: t.to_string(), colour: i, hidden: false, from: -10.0, to: 10.0 }).collect()).collect() }

pub fn page() -> gtk::Widget {
    let plot = Plot::new();
    let list = vbox!(4;);
    let lab = Rc::new(Lab { plot: plot.clone(), list: list.clone(), lines: RefCell::default(), angle: Cell::new(Angle::Rad), next: Cell::default(), save: RefCell::default() });
    let last: Vec<Saved> = std::fs::read(store()).ok().and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or_default();
    lab.load(if last.is_empty() { examples().remove(0) } else { last });

    let add = button("Add line", &["suggested"]);
    add.connect_clicked(glib::clone!(#[weak] lab, move |_| { lab.add(usize::MAX, None).entry.grab_focus(); }));
    let more = gtk::MenuButton::builder().label("Examples").valign(gtk::Align::Center).build();
    let menu = vbox!(0;);
    let pop = gtk::Popover::builder().child(&menu).build();
    for (i, (name, _)) in EXAMPLES.iter().enumerate() {
        let b = gtk::Button::builder().child(&label(name, &[])).css_classes(["flat"]).build();
        b.connect_clicked(glib::clone!(#[weak] lab, #[weak] pop, move |_| { pop.popdown(); lab.plot.home(); lab.load(examples().remove(i)); }));
        menu.append(&b);
    }
    more.set_popover(Some(&pop));
    let (open, keep_as) = (icon_button("folder_open", "Open a saved graph"), icon_button("save", "Save the lines"));
    open.connect_clicked(glib::clone!(#[weak] lab, move |b| {
        let w = window_of(b);
        gtk::FileDialog::builder().title("Open a graph").build().open(w.clone().as_ref(), gio::Cancellable::NONE, move |r| if let Some(p) = r.ok().and_then(|f| f.path()) {
            match std::fs::read(&p).map_err(|e| e.to_string()).and_then(|d| serde_json::from_slice(&d).map_err(|_| "This is not a graph from this app.".to_string())) { Ok(l) => lab.load(l), Err(e) => alert(w.as_ref(), "The graph was not opened", &e) }
        });
    }));
    keep_as.connect_clicked(glib::clone!(#[weak] lab, move |b| {
        let w = window_of(b);
        gtk::FileDialog::builder().title("Save the lines").initial_name("Graph.breteus-graph").build().save(w.clone().as_ref(), gio::Cancellable::NONE, move |r| if let Some(p) = r.ok().and_then(|f| f.path()) && let Err(e) = write_file(&p, serde_json::to_string_pretty(&lab.saved()).unwrap_or_default().as_bytes()) { alert(w.as_ref(), "The graph was not saved", &e.to_string()); });
    }));
    let web = button("desmos.com", &["flat"]);
    web.set_tooltip_text(Some("The original Desmos calculator, on its website"));
    web.connect_clicked(|_| launch(&["google-chrome-stable", "https://www.desmos.com/calculator"]));

    let help = wrapped("y = 2x · x² + y² = 9 · y < x · r = 3 sin(2θ) as theta · (1, 2) · (cos t, sin t) {0 < t < 2pi} · f(x) = … · f'(x) · {x < 0: −x, x} · sum(1/n^2, n, 1, 50) · int(f(u), u, 0, x)", &["body-sm", "muted"]);
    // Without a limit the text asks for the width of one long line.
    help.set_max_width_chars(44);
    let side = vbox!(8; hbox!(6; add, more, gtk::Box::builder().hexpand(true).build(), open, keep_as), scrolled(&list), help, web);
    for m in [gtk::Widget::set_margin_top, gtk::Widget::set_margin_bottom, gtk::Widget::set_margin_start, gtk::Widget::set_margin_end] { m(side.upcast_ref(), 12); }
    side.set_size_request(360, -1);
    side.set_hexpand(false);
    let bar = tools(&plot, glib::clone!(#[weak] lab, move |a| { lab.angle.set(a); lab.update(); }));
    let page = hbox!(0; side, over(&plot, &bar));
    keep(&page, lab);
    page.upcast()
}
