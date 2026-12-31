//! The programmer's calculator: one number in four bases and as single bits.
use crate::{insert, key, pad::keep, programmer::{Width, evaluate, show}};
use breteus_ui::{gtk, gtk::{gdk, glib, prelude::*}, *};
use std::{cell::Cell, rc::Rc};

const BASES: [(&str, u32); 4] = [("HEX", 16), ("DEC", 10), ("OCT", 8), ("BIN", 2)];

struct Page { entry: gtk::Entry, note: gtk::Label, base: Cell<u32>, width: Cell<Width>, value: Cell<u64>, rows: Vec<(u32, gtk::Button, gtk::Label)>, bits: Vec<gtk::Button>, digits: std::cell::RefCell<Vec<(u32, gtk::Button)>> }

impl Page {
    fn update(&self) {
        let (base, w) = (self.base.get(), self.width.get());
        match evaluate(&self.entry.text(), base, w) { Ok(v) => { self.value.set(v); self.note.set_text(""); } Err(e) => self.note.set_text(if e.starts_with("Something is missing") { "" } else { &e }) }
        let v = self.value.get();
        for (b, row, text) in &self.rows { text.set_text(&show(v, *b, w)); if *b == base { row.add_css_class("selected"); } else { row.remove_css_class("selected"); } }
        for (i, b) in self.bits.iter().enumerate() {
            let on = v >> i & 1 == 1;
            b.set_label(if on { "1" } else { "0" });
            b.set_sensitive((i as u32) < w.bits);
            if on { b.add_css_class("on") } else { b.remove_css_class("on") }
        }
        for (d, b) in self.digits.borrow().iter() { b.set_sensitive(*d < base); }
    }
    /// Show a number as the new line.
    fn set(&self, v: u64) { self.entry.set_text(&show(v, self.base.get(), self.width.get())); self.entry.set_position(-1); }
    fn set_base(&self, base: u32) { let v = self.value.get(); self.base.set(base); if self.entry.text().is_empty() { self.update(); } else { self.set(v); } self.update(); }
    fn write(&self, text: &str) { insert(&self.entry, text); self.entry.grab_focus_without_selecting(); }
}

pub fn page() -> gtk::Widget {
    let entry = gtk::Entry::builder().placeholder_text("0").xalign(1.0).hexpand(true).css_classes(["sum"]).max_length(2000).build();
    entry.update_property(&[gtk::accessible::Property::Label("Calculation")]);
    let note = ellipsized("", &["error-text"]);
    note.set_xalign(1.0);
    let bases = gtk::Grid::builder().column_spacing(4).row_spacing(4).column_homogeneous(true).build();
    let rows = BASES.map(|(name, base)| {
        let text = ellipsized("0", &["mono"]);
        text.set_hexpand(true);
        let b = gtk::Button::builder().child(&hbox!(16; label(name, &["mono", "muted"]), text)).css_classes(["card"]).focus_on_click(false).tooltip_text(format!("Type in {name}")).build();
        let n = [16, 8, 10, 2].iter().position(|x| *x == base).unwrap_or(0) as i32;
        bases.attach(&b, n % 2, n / 2, 1, 1);
        (base, b, text)
    });
    let bit_grid = gtk::Grid::builder().column_spacing(1).row_spacing(2).halign(gtk::Align::Center).build();
    let bits: Vec<gtk::Button> = (0..64).map(|i| {
        let b = gtk::Button::builder().label("0").css_classes(["bit"]).focus_on_click(false).focusable(false).tooltip_text(format!("Bit {i}")).build();
        let column = 31 - i % 32;
        // A gap after every four.
        bit_grid.attach(&b, column + column / 4, (1 - i / 32) * 2, 1, 1);
        if i % 4 == 0 { let n = label(&i.to_string(), &["bit-number"]); bit_grid.attach(&n, column + column / 4, (1 - i / 32) * 2 + 1, 1, 1); if column < 31 { let gap = gtk::Box::new(gtk::Orientation::Horizontal, 0); gap.set_size_request(8, 1); bit_grid.attach(&gap, column + column / 4 + 1, (1 - i / 32) * 2, 1, 1); } }
        b
    }).collect();
    let page = Rc::new(Page { entry: entry.clone(), note: note.clone(), base: Cell::new(10), width: Cell::new(Width { bits: 64, signed: true }), value: Cell::new(0), rows: rows.into(), bits, digits: Default::default() });
    for (base, b, _) in &page.rows { let base = *base; b.connect_clicked(glib::clone!(#[weak] page, move |_| page.set_base(base))); }
    for (i, b) in page.bits.iter().enumerate() { b.connect_clicked(glib::clone!(#[weak] page, move |_| page.set(page.value.get() ^ 1 << i))); }
    entry.connect_changed(glib::clone!(#[weak] page, move |_| page.update()));
    let equals = glib::clone!(#[weak] page, move || if evaluate(&page.entry.text(), page.base.get(), page.width.get()).is_ok() { page.set(page.value.get()); });
    entry.connect_activate(glib::clone!(#[strong] equals, move |_| equals()));
    on_key(&entry, glib::clone!(#[weak] page, #[strong] equals, #[upgrade_or] false, move |_, key, _| match key { gdk::Key::Escape => { page.entry.set_text(""); true } gdk::Key::equal => { equals(); true } _ => false }));

    let widths = [("64 bits", 64), ("32 bits", 32), ("16 bits", 16), ("8 bits", 8)];
    let width = gtk::DropDown::from_strings(&widths.map(|w| w.0));
    width.update_property(&[gtk::accessible::Property::Label("Width")]);
    let signed = gtk::CheckButton::builder().label("Signed").active(true).focus_on_click(false).build();
    let change = glib::clone!(#[weak] page, #[weak] width, #[weak] signed, move || {
        let v = page.value.get();
        page.width.set(Width { bits: widths[width.selected() as usize].1, signed: signed.is_active() });
        // A number that is too wide now loses its upper bits, as in a processor.
        page.value.set(v & page.width.get().mask());
        if !page.entry.text().is_empty() { page.set(page.value.get()); }
        page.update();
    });
    width.connect_selected_notify(glib::clone!(#[strong] change, move |_| change()));
    signed.connect_toggled(move |_| change());

    let grid = gtk::Grid::builder().row_spacing(4).column_spacing(4).row_homogeneous(true).column_homogeneous(true).vexpand(true).build();
    const KEYS: [[(&str, &str); 7]; 5] = [
        [("AND", " AND "), ("OR", " OR "), ("A", "A"), ("(", "("), (")", ")"), ("CE", ""), ("⌫", "")],
        [("XOR", " XOR "), ("NOT", " NOT "), ("B", "B"), ("7", "7"), ("8", "8"), ("9", "9"), ("÷", "÷")],
        [("NAND", " NAND "), ("NOR", " NOR "), ("C", "C"), ("4", "4"), ("5", "5"), ("6", "6"), ("×", "×")],
        [("<<", " << "), (">>", " >> "), ("D", "D"), ("1", "1"), ("2", "2"), ("3", "3"), ("−", "−")],
        [("ROL", " ROL "), ("ROR", " ROR "), ("E", "E"), ("F", "F"), ("0", "0"), ("mod", " MOD "), ("+", "+")],
    ];
    for (y, row) in KEYS.iter().enumerate() { for (x, (text, what)) in row.iter().enumerate() {
        let digit = char::to_digit(text.chars().next().unwrap_or(' '), 16).filter(|_| text.len() == 1);
        let b = match *text {
            "CE" => key(text, "op", "Clear", glib::clone!(#[weak] page, move || page.entry.set_text(""))),
            "⌫" => key(text, "op", "Delete", glib::clone!(#[weak] page, move || { let at = page.entry.position(); if page.entry.selection_bounds().is_some() { page.entry.delete_selection(); } else if at > 0 { page.entry.delete_text(at - 1, at); } })),
            _ => key(text, if digit.is_some() { "digit" } else { "op" }, match *text { "<<" => "Shift left", ">>" => "Shift right", "ROL" => "Rotate left", "ROR" => "Rotate right", _ => "" }, glib::clone!(#[weak] page, move || page.write(what))),
        };
        if let Some(d) = digit { page.digits.borrow_mut().push((d, b.clone())); }
        grid.attach(&b, x as i32, y as i32, 1, 1);
    } }
    grid.attach(&key("=", "equals", "Calculate (Enter)", equals), 0, 5, 7, 1);
    let options = hbox!(12; width, signed, expand(note));
    let all = vbox!(6; entry, options, bases, bit_grid, grid);
    all.add_css_class("tight");
    for m in [gtk::Widget::set_margin_top, gtk::Widget::set_margin_bottom, gtk::Widget::set_margin_start, gtk::Widget::set_margin_end] { m(all.upcast_ref(), 12); }
    page.update();
    keep(&all, page);
    all.upcast()
}
