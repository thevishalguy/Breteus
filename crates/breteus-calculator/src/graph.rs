//! The graphing calculator: up to six functions of x, a table of values, and what is worth knowing about them.
use crate::{expr::{Angle, Code, Scope, derivative, integral, read, show}, pad::keep, plot::{COLOURS, Item, Kind, Mark, Plot}};
use breteus_ui::{gtk, gtk::{glib, prelude::*}, *};
use std::{cell::{Cell, RefCell}, rc::Rc};

pub struct Graph { plot: Rc<Plot>, entries: Vec<(gtk::Entry, gtk::Label)>, angle: Cell<Angle>, codes: RefCell<Vec<(usize, Code)>>, from: gtk::Entry, step: gtk::Entry, table: gtk::Label, found: gtk::Label, a: gtk::Entry, b: gtk::Entry, area: gtk::Label }

/// The colour of a curve as a small square.
pub fn swatch(colour: usize) -> gtk::DrawingArea {
    let d = gtk::DrawingArea::builder().content_width(12).content_height(12).valign(gtk::Align::Center).build();
    d.set_draw_func(move |_, cr, _, _| { let [r, g, b] = COLOURS[colour % COLOURS.len()]; cr.set_source_rgb(r, g, b); let _ = cr.paint(); });
    d
}

/// Buttons over the plane that both graph modes have.
pub fn tools(plot: &Rc<Plot>, angle: impl Fn(Angle) + 'static) -> gtk::Box {
    let act = |icon: &str, tip: &str, f: fn(&Plot)| { let b = icon_button(icon, tip); b.connect_clicked(glib::clone!(#[weak] plot, move |_| f(&plot))); b };
    let degrees = gtk::Button::builder().label("RAD").css_classes(["mono"]).tooltip_text("Angles in radians or degrees").valign(gtk::Align::Center).build();
    degrees.connect_clicked(move |b| { let deg = b.label().is_some_and(|l| l == "RAD"); b.set_label(if deg { "DEG" } else { "RAD" }); angle(if deg { Angle::Deg } else { Angle::Rad }); });
    let save = icon_button("image", "Save as a picture");
    save.connect_clicked(glib::clone!(#[weak] plot, move |b| {
        let w = window_of(b);
        gtk::FileDialog::builder().title("Save the graph").initial_name("Graph.png").build().save(w.clone().as_ref(), gtk::gio::Cancellable::NONE, move |r| if let Some(p) = r.ok().and_then(|f| f.path()) && let Err(e) = plot.png(&p) { alert(w.as_ref(), "The picture was not saved", &e); });
    }));
    hbox!(4; degrees, act("remove", "Smaller (−)", |p| p.zoom(0.7, None)), act("add", "Larger (+)", |p| p.zoom(1.4, None)), act("home", "Back to the middle (Home)", |p| p.home()), save)
}

impl Graph {
    fn number(&self, e: &gtk::Entry) -> Option<f64> { Scope::new(self.angle.get()).value(&e.text()).ok().filter(|v| v.is_finite()) }

    fn update(&self) {
        let scope = Scope::new(self.angle.get());
        let mut codes = Vec::new();
        for (i, (entry, note)) in self.entries.iter().enumerate() {
            let text = entry.text();
            // "y =" may be typed or left away.
            let text = text.trim().strip_prefix('y').and_then(|t| t.trim_start().strip_prefix('=')).unwrap_or(&text);
            let code = if text.trim().is_empty() { Err(String::new()) } else { read(text, &|_| false).and_then(|r| if r.signs.is_empty() { scope.compile(&r.sides[0], &["x".into()]) } else { Err("Equations and < belong into the Graph Lab".into()) }) };
            match code { Ok(c) => { note.set_text(""); codes.push((i, c)); } Err(e) => note.set_text(&e) }
            note.set_visible(!note.text().is_empty());
        }
        self.plot.set(codes.iter().map(|(i, c)| Item { kind: Kind::Y(c.clone()), colour: *i }).collect());
        self.codes.replace(codes);
        self.tables();
    }

    fn tables(&self) {
        let codes = self.codes.borrow();
        let column = |t: String| { let n = t.chars().count(); if n > 10 { t.chars().take(10).collect() } else { format!("{}{t}", " ".repeat(10 - n)) } };
        let mut text = column("x".into());
        for (i, _) in codes.iter().take(3) { text += &column(format!("y{}", i + 1)); }
        if let (Some(from), Some(step)) = (self.number(&self.from), self.number(&self.step)) {
            for n in 0..11 { let x = from + step * f64::from(n); text += "\n"; text += &column(show(x, 6)); for (_, c) in codes.iter().take(3) { text += &column(show(c.at(x), 6)); } }
        }
        self.table.set_text(&text);
        let mut lines = Vec::new();
        if let (Some(a), Some(b)) = (self.number(&self.a), self.number(&self.b)) {
            for (i, c) in codes.iter() {
                lines.push(format!("y{}  area {}", i + 1, show(integral(&mut |x| c.at(x), a, b), 8)));
                lines.push(format!("    slope at {}: {}", show(a, 5), show(derivative(&mut |x| c.at(x), a, 1), 8)));
            }
        }
        self.area.set_text(&lines.join("\n"));
    }

    fn marks(&self, marks: &[Mark]) {
        let names: Vec<usize> = self.codes.borrow().iter().map(|c| c.0 + 1).collect();
        let mut lines: Vec<String> = marks.iter().take(24).map(|m| format!("y{} {}: ({}, {})", names.get(m.item).copied().unwrap_or(0), m.what.name().to_lowercase(), show(m.x, 6), show(m.y, 6))).collect();
        if marks.len() > 24 { lines.push(format!("and {} more", marks.len() - 24)); }
        self.found.set_text(&if lines.is_empty() { "Nothing in the part you see".to_string() } else { lines.join("\n") });
    }
}

pub fn page() -> gtk::Widget {
    let plot = Plot::new();
    let functions = vbox!(6;);
    let entries: Vec<_> = (0..6).map(|i| {
        let entry = gtk::Entry::builder().placeholder_text(["x^2 − 4", "sin(x)", "", "", "", ""][i]).hexpand(true).css_classes(["mono"]).max_length(2000).build();
        entry.update_property(&[gtk::accessible::Property::Label(&format!("Function y{}", i + 1))]);
        let note = wrapped("", &["body-sm", "error-text"]);
        note.set_visible(false);
        functions.append(&vbox!(2; hbox!(8; swatch(i), label(&format!("y{} =", i + 1), &["mono"]), entry), note));
        (entry, note)
    }).collect();
    let small = |text: &str, name: &str| { let e = gtk::Entry::builder().text(text).width_chars(6).max_width_chars(8).css_classes(["mono"]).build(); e.update_property(&[gtk::accessible::Property::Label(name)]); e };
    let mono = || { let l = label("", &["mono"]); l.set_selectable(true); l.set_can_focus(false); l };
    let g = Rc::new(Graph { plot: plot.clone(), entries, angle: Cell::new(Angle::Rad), codes: RefCell::default(), from: small("−5", "Table from"), step: small("1", "Table step"), table: mono(), found: mono(), a: small("0", "From"), b: small("1", "To"), area: mono() });
    for (e, _) in &g.entries { e.connect_changed(glib::clone!(#[weak] g, move |_| g.update())); }
    for e in [&g.from, &g.step, &g.a, &g.b] { e.connect_changed(glib::clone!(#[weak] g, move |_| g.tables())); }
    plot.on_found(glib::clone!(#[weak] g, move |m| g.marks(m)));
    let side = vbox!(12; functions, label("Points in view", &["title"]), g.found.clone(), label("Area and slope", &["title"]), hbox!(8; label("from", &["muted"]), g.a.clone(), label("to", &["muted"]), g.b.clone()), g.area.clone(),
        label("Table", &["title"]), hbox!(8; label("from", &["muted"]), g.from.clone(), label("step", &["muted"]), g.step.clone()), g.table.clone());
    for m in [gtk::Widget::set_margin_top, gtk::Widget::set_margin_bottom, gtk::Widget::set_margin_start, gtk::Widget::set_margin_end] { m(side.upcast_ref(), 12); }
    let scroll = scrolled(&side);
    scroll.set_hexpand(false);
    scroll.set_size_request(360, -1);
    let bar = tools(&plot, glib::clone!(#[weak] g, move |a| { g.angle.set(a); g.update(); }));
    let page = hbox!(0; scroll, over(&plot, &bar));
    g.update();
    keep(&page, g);
    page.upcast()
}

/// The plane with its buttons in the upper right corner.
pub fn over(plot: &Rc<Plot>, bar: &gtk::Box) -> gtk::Overlay {
    bar.set_halign(gtk::Align::End);
    bar.set_valign(gtk::Align::Start);
    bar.set_margin_top(8);
    bar.set_margin_end(8);
    let o = gtk::Overlay::builder().child(&plot.area).hexpand(true).vexpand(true).build();
    o.add_overlay(bar);
    o
}
