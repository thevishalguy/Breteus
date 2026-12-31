//! Normal and scientific calculator: one line to type in, the result as you type, memory and history.
use crate::{expr::{Angle, Scope, show}, insert, key};
use breteus_ui::{gtk, gtk::{gdk, glib, prelude::*}, *};
use std::{cell::{Cell, RefCell}, rc::Rc};

struct Pad { entry: gtk::Entry, result: gtk::Label, history: gtk::Box, scope: RefCell<Scope>, memory: Cell<f64>, memory_label: gtk::Label,
    /// The line shows a result, which the next number replaces and the next operator continues.
    done: Cell<bool> }

pub fn normal() -> gtk::Widget { page(false) }
pub fn scientific() -> gtk::Widget { page(true) }

impl Pad {
    fn value(&self) -> Result<f64, String> { self.scope.borrow().value(&self.entry.text()) }

    fn preview(&self) {
        let text = self.entry.text();
        let shown = match self.value() { _ if text.trim().is_empty() => String::new(), Ok(v) => format!("= {}", show(v, 14)), Err(_) => String::new() };
        self.result.set_text(&shown);
        self.result.remove_css_class("error-text");
    }

    fn equals(self: &Rc<Self>) {
        let line = self.entry.text().to_string();
        if line.trim().is_empty() { return; }
        match self.value() {
            Err(e) => { self.result.set_text(&e); self.result.add_css_class("error-text"); }
            Ok(v) => {
                let text = show(v, 14);
                self.remember(&line, &text);
                self.scope.borrow_mut().values.insert("ans".into(), v);
                self.entry.set_text(&text);
                self.entry.set_position(-1);
                self.result.set_text(&if v.is_nan() { "This has no value among the real numbers".into() } else if v.is_infinite() { "Too large, or divided by zero".into() } else { format!("{line} =") });
                self.done.set(true);
            }
        }
    }

    fn remember(self: &Rc<Self>, line: &str, text: &str) {
        let b = gtk::Button::builder().child(&vbox!(2; ellipsized(line, &["mono", "muted"]), ellipsized(&format!("= {text}"), &["mono"]))).css_classes(["flat"]).focus_on_click(false).tooltip_text("Use it again").build();
        let (line, text) = (line.to_string(), text.to_string());
        b.connect_clicked(glib::clone!(#[weak(rename_to = this)] self, move |_| { let _ = &text; this.done.set(false); this.entry.set_text(&line); this.entry.set_position(-1); this.entry.grab_focus_without_selecting(); }));
        self.history.prepend(&b);
        // The oldest ones make room.
        let mut n = 0;
        let mut at = self.history.first_child();
        while let Some(c) = at { at = c.next_sibling(); n += 1; if n > 100 { self.history.remove(&c); } }
    }

    fn write(&self, text: &str) {
        if self.done.replace(false) && !text.starts_with(['+', '−', '×', '÷', '^', '%', '!', '²', '³']) && !text.starts_with(" mod") { self.entry.set_text(""); }
        insert(&self.entry, text);
        self.entry.grab_focus_without_selecting();
    }
    /// Put the whole line into something, such as 1/(…).
    fn wrap(&self, before: &str, after: &str) {
        let text = self.entry.text();
        self.done.set(false);
        self.entry.set_text(&format!("{before}{text}{after}"));
        self.entry.set_position(-1);
    }
    fn set_memory(&self, v: f64) { self.memory.set(v); self.memory_label.set_text(&if v == 0.0 { String::new() } else { format!("M {}", show(v, 8)) }); }
}

fn page(scientific: bool) -> gtk::Widget {
    let entry = gtk::Entry::builder().placeholder_text("0").xalign(1.0).hexpand(true).css_classes(["sum"]).max_length(2000).build();
    entry.update_property(&[gtk::accessible::Property::Label("Calculation")]);
    let result = ellipsized("", &["mono", "muted", "result"]);
    result.set_xalign(1.0);
    result.set_selectable(true);
    result.set_can_focus(false);
    let history = vbox!(2;);
    let pad = Rc::new(Pad { entry: entry.clone(), result: result.clone(), history: history.clone(), scope: RefCell::new(Scope::new(if scientific { Angle::Deg } else { Angle::Rad })), memory: Cell::default(), memory_label: label("", &["mono", "accent-text"]), done: Cell::default() });
    pad.scope.borrow_mut().values.insert("ans".into(), 0.0);

    entry.connect_changed(glib::clone!(#[weak] pad, move |_| if !pad.done.get() { pad.preview(); }));
    entry.connect_activate(glib::clone!(#[weak] pad, move |_| pad.equals()));
    // The keyboard: * and / become × and ÷, = calculates, Esc clears, and a number after a result starts anew.
    on_key(&entry, glib::clone!(#[weak] pad, #[upgrade_or] false, move |_, key, mods| {
        if mods.intersects(gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::ALT_MASK) { return false; }
        match key {
            gdk::Key::Escape => { pad.done.set(false); pad.entry.set_text(""); }
            gdk::Key::equal => pad.equals(),
            gdk::Key::asterisk | gdk::Key::KP_Multiply => pad.write("×"), gdk::Key::slash | gdk::Key::KP_Divide => pad.write("÷"), gdk::Key::minus | gdk::Key::KP_Subtract => pad.write("−"),
            gdk::Key::BackSpace | gdk::Key::Left | gdk::Key::Right | gdk::Key::Home | gdk::Key::End | gdk::Key::Delete => { pad.done.set(false); return false; }
            k => match k.to_unicode() { Some(c) if !c.is_control() => pad.write(&c.to_string()), _ => return false },
        }
        true
    }));

    let grid = gtk::Grid::builder().row_spacing(4).column_spacing(4).row_homogeneous(true).column_homogeneous(true).vexpand(true).hexpand(true).build();
    let write = |t: &'static str| -> Box<dyn Fn()> { let p = pad.clone(); Box::new(move || p.write(t)) };
    let act = |f: fn(&Rc<Pad>)| -> Box<dyn Fn()> { let p = pad.clone(); Box::new(move || f(&p)) };
    // Text, class, explanation, what it does. The rows from top to bottom.
    type Key = (&'static str, &'static str, &'static str, Box<dyn Fn()>);
    let digits: [[Key; 4]; 6] = [
        [("%", "op", "Percent: 200 + 10% is 220", write("%")), ("CE", "op", "Clear the line", act(|p| { p.done.set(false); p.entry.set_text(""); })), ("C", "op", "Clear the line and the result", act(|p| { p.done.set(false); p.entry.set_text(""); p.result.set_text(""); p.scope.borrow_mut().values.insert("ans".into(), 0.0); })), ("⌫", "op", "Delete", act(|p| { p.done.set(false); let at = p.entry.position(); if p.entry.selection_bounds().is_some() { p.entry.delete_selection(); } else if at > 0 { p.entry.delete_text(at - 1, at); } }))],
        [("1/x", "op", "One divided by the line", act(|p| p.wrap("1÷(", ")"))), ("x²", "op", "Square", write("²")), ("√x", "op", "Square root", write("√(¦)")), ("÷", "op", "Divide", write("÷"))],
        [("7", "digit", "", write("7")), ("8", "digit", "", write("8")), ("9", "digit", "", write("9")), ("×", "op", "Multiply", write("×"))],
        [("4", "digit", "", write("4")), ("5", "digit", "", write("5")), ("6", "digit", "", write("6")), ("−", "op", "Subtract", write("−"))],
        [("1", "digit", "", write("1")), ("2", "digit", "", write("2")), ("3", "digit", "", write("3")), ("+", "op", "Add", write("+"))],
        [("±", "digit", "Change the sign of the line", act(|p| { let t = p.entry.text(); match t.strip_prefix("−(").and_then(|t| t.strip_suffix(')')) { Some(inner) => p.entry.set_text(inner), None => p.wrap("−(", ")") } p.entry.set_position(-1); })), ("0", "digit", "", write("0")), (".", "digit", "Point", write(".")), ("=", "equals", "Calculate (Enter)", act(|p| p.equals()))],
    ];
    let side = if scientific { 5 } else { 0 };
    for (row, keys) in digits.into_iter().enumerate() { for (column, (text, class, tip, run)) in keys.into_iter().enumerate() { grid.attach(&key(text, class, tip, run), column as i32 + side, row as i32, 1, 1); } }

    let top = hbox!(4;);
    if scientific {
        let angle = gtk::Button::builder().label("DEG").css_classes(["mono"]).tooltip_text("Angles in degrees, radians or gradians").focus_on_click(false).build();
        angle.connect_clicked(glib::clone!(#[weak] pad, move |b| {
            let next = match pad.scope.borrow().angle { Angle::Deg => (Angle::Rad, "RAD"), Angle::Rad => (Angle::Grad, "GRAD"), Angle::Grad => (Angle::Deg, "DEG") };
            pad.scope.borrow_mut().angle = next.0;
            b.set_label(next.1);
            pad.done.set(false);
            pad.preview();
        }));
        let second = gtk::ToggleButton::builder().label("2nd").css_classes(["mode"]).tooltip_text("Inverse functions").focus_on_click(false).build();
        top.append(&angle);
        top.append(&second);
        // Text and what it writes, first and with 2nd.
        const FUNCTIONS: [[(&str, &str, &str, &str); 5]; 6] = [
            [("sin", "sin(¦)", "sin⁻¹", "asin(¦)"), ("cos", "cos(¦)", "cos⁻¹", "acos(¦)"), ("tan", "tan(¦)", "tan⁻¹", "atan(¦)"), ("π", "π", "τ", "τ"), ("e", "e", "φ", "φ")],
            [("sinh", "sinh(¦)", "sinh⁻¹", "asinh(¦)"), ("cosh", "cosh(¦)", "cosh⁻¹", "acosh(¦)"), ("tanh", "tanh(¦)", "tanh⁻¹", "atanh(¦)"), ("(", "(", "(", "("), (")", ")", ")", ")")],
            [("ln", "ln(¦)", "eˣ", "e^(¦)"), ("log", "log(¦)", "10ˣ", "10^(¦)"), ("logₐ", "log_2(¦)", "2ˣ", "2^(¦)"), ("|x|", "abs(¦)", "sign", "sign(¦)"), ("n!", "!", "Γ", "gamma(¦)")],
            [("xʸ", "^", "ʸ√x", "root(¦, )"), ("x³", "³", "∛x", "cbrt(¦)"), ("EXP", "×10^", "EXP", "×10^"), ("mod", " mod ", "gcd", "gcd(¦, )"), ("ans", "ans", "rand", "random()")],
            [("nCr", " nCr ", "lcm", "lcm(¦, )"), ("nPr", " nPr ", "round", "round(¦)"), ("⌊x⌋", "floor(¦)", "⌈x⌉", "ceil(¦)"), ("sec", "sec(¦)", "sec⁻¹", "asec(¦)"), ("csc", "csc(¦)", "csc⁻¹", "acsc(¦)")],
            [("Σ", "sum(¦, n, 1, 10)", "∏", "prod(¦, n, 1, 5)"), ("∫", "int(¦, x, 0, 1)", "∫", "int(¦, x, 0, 1)"), ("mean", "mean(¦)", "median", "median(¦)"), ("min", "min(¦)", "max", "max(¦)"), ("cot", "cot(¦)", "stdev", "stdev(¦)")],
        ];
        for (row, keys) in FUNCTIONS.iter().enumerate() { for (column, (one, first, two, other)) in keys.iter().enumerate() {
            let b = key(one, "op", "", glib::clone!(#[weak] pad, #[weak] second, move || pad.write(if second.is_active() { other } else { first })));
            second.connect_toggled(glib::clone!(#[weak] b, move |s| b.set_label(if s.is_active() { two } else { one })));
            grid.attach(&b, column as i32, row as i32, 1, 1);
        } }
    }
    let memory: [(&str, &str, fn(&Rc<Pad>)); 5] = [
        ("MC", "Clear the memory", |p| p.set_memory(0.0)), ("MR", "Write the memory", |p| { let t = show(p.memory.get(), 14); p.write(&t); }),
        ("M+", "Add the result to the memory", |p| if let Ok(v) = p.value() { p.set_memory(p.memory.get() + v); }), ("M−", "Subtract the result from the memory", |p| if let Ok(v) = p.value() { p.set_memory(p.memory.get() - v); }), ("MS", "Keep the result in the memory", |p| if let Ok(v) = p.value() { p.set_memory(v); })];
    for (text, tip, f) in memory { let b = key(text, "op", tip, act(f)); b.set_vexpand(false); b.set_hexpand(false); top.append(&b); }
    top.append(&expand(pad.memory_label.clone()));
    let copy = icon_button("content_copy", "Copy the result");
    copy.set_focus_on_click(false);
    copy.connect_clicked(glib::clone!(#[weak] pad, move |b| if let Ok(v) = pad.value() { b.clipboard().set_text(&show(v, 14).replace('−', "-")); }));
    top.append(&copy);

    let clear = button("Clear", &["flat"]);
    clear.connect_clicked(glib::clone!(#[weak] history, move |_| clear_box(&history)));
    let past = vbox!(8; hbox!(8; expand(label("History", &["title"])), clear), scrolled(&history));
    past.set_size_request(200, -1);
    past.set_hexpand(false);
    let left = expand(vbox!(8; entry, result, top, grid));
    let page = hbox!(16; left, past);
    for m in [gtk::Widget::set_margin_top, gtk::Widget::set_margin_bottom, gtk::Widget::set_margin_start, gtk::Widget::set_margin_end] { m(page.upcast_ref(), 16); }
    // The page keeps its state alive; everything else refers to it weakly.
    keep(&page, pad);
    page.upcast()
}
/// Tie a value to the life of a widget.
pub fn keep<T: 'static>(w: &impl IsA<gtk::Widget>, value: Rc<T>) { w.as_ref().connect_destroy(move |_| { let _ = &value; }); }
