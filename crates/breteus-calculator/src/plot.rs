//! The coordinate plane: draws curves, areas and points, moves with the mouse, and finds the points that matter.
use crate::expr::{Cmp, Code, show};
use breteus_ui::{gtk, gtk::{cairo, gdk, glib, prelude::*}, on_key};
use std::{cell::{Cell, RefCell}, rc::Rc};

pub const COLOURS: [[f64; 3]; 8] = [[0.96, 0.62, 0.04], [0.22, 0.74, 0.97], [0.97, 0.44, 0.44], [0.06, 0.73, 0.51], [0.65, 0.55, 0.98], [0.98, 0.44, 0.52], [0.18, 0.83, 0.75], [0.91, 0.89, 0.86]];

#[derive(Clone, Debug)]
pub enum Kind {
    /// y as a function of x, x as a function of y.
    Y(Code), X(Code),
    /// r as a function of the angle; x and y as functions of t. With the range of the running value.
    Polar(Code, (f64, f64)), Param(Code, Code, (f64, f64)),
    Points(Vec<(f64, f64)>),
    /// Every place where the comparisons between the neighbours hold.
    Relation(Vec<Code>, Vec<Cmp>),
}
#[derive(Clone, Debug)]
pub struct Item { pub kind: Kind, pub colour: usize }

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum What { Zero, Low, High, Cross, Axis }
impl What { pub fn name(self) -> &'static str { match self { Self::Zero => "Zero", Self::Low => "Minimum", Self::High => "Maximum", Self::Cross => "Intersection", Self::Axis => "Crosses y" } } }
#[derive(Clone, Debug, PartialEq)]
pub struct Mark { pub what: What, pub x: f64, pub y: f64, pub item: usize }

/// The middle of the picture in units, and how many pixels a unit takes.
#[derive(Clone, Copy, Debug)]
struct View { cx: f64, cy: f64, scale: f64 }
const HOME: View = View { cx: 0.0, cy: 0.0, scale: 40.0 };

pub struct Plot { me: std::rc::Weak<Plot>, pub area: gtk::DrawingArea, view: Cell<View>, items: RefCell<Vec<Item>>, marks: RefCell<Vec<Mark>>, pointer: Cell<Option<(f64, f64)>>, wait: RefCell<Option<glib::SourceId>>, found: RefCell<Option<Rc<dyn Fn(&[Mark])>>> }

/// 1, 2 or 5 times a power of ten, at least as large as asked.
fn nice(least: f64) -> f64 { let p = 10f64.powf(least.log10().floor()); [1.0, 2.0, 5.0, 10.0].into_iter().map(|m| m * p).find(|s| *s >= least * 0.999_999).unwrap_or(10.0 * p) }

/// Whether a function jumps between two places instead of just being steep.
fn jumps(f: &mut dyn FnMut(f64) -> f64, mut a: f64, mut b: f64, height: f64) -> bool {
    let (mut fa, mut fb) = (f(a), f(b));
    for _ in 0..40 {
        if (fa - fb).abs() < height / 4.0 { return false; }
        let m = (a + b) / 2.0;
        let fm = f(m);
        if !fm.is_finite() { return true; }
        if (fa - fm).abs() > (fm - fb).abs() { (b, fb) = (m, fm); } else { (a, fa) = (m, fm); }
    }
    true
}

fn bisect(f: &mut dyn FnMut(f64) -> f64, mut a: f64, mut b: f64) -> f64 {
    let mut fa = f(a);
    for _ in 0..80 {
        let m = (a + b) / 2.0;
        let fm = f(m);
        if fm == 0.0 { return m; }
        if (fa < 0.0) == (fm < 0.0) { (a, fa) = (m, fm); } else { b = m; }
    }
    (a + b) / 2.0
}
/// The lowest point between two places (golden section).
fn lowest(f: &mut dyn FnMut(f64) -> f64, mut a: f64, mut b: f64) -> f64 {
    let g = 0.618_033_988_749_895;
    for _ in 0..80 { let (l, r) = (b - g * (b - a), a + g * (b - a)); if f(l) < f(r) { b = r } else { a = l } }
    (a + b) / 2.0
}
/// 0.9999999999 found by halving is 1.
fn tidy(v: f64, unit: f64) -> f64 { let r = (v / unit * 1e7).round() * unit / 1e7; if (r - v).abs() < unit * 1e-7 { r } else { v } }

/// Zeros, turning points and intersections of the curves y = f(x) between two places.
pub fn interesting(curves: &[(usize, Code)], from: f64, to: f64) -> Vec<Mark> {
    const STEPS: usize = 800;
    const MOST: usize = 60;
    let mut out: Vec<Mark> = Vec::new();
    let unit = nice((to - from) / 10.0);
    // A little past the edges, and not exactly on whole numbers, where zeros like to be.
    let step = (to - from) / STEPS as f64;
    let at = |i: usize| from + step * (i as f64 - 0.382);
    let mut put = |what: What, x: f64, y: f64, item: usize| {
        let (x, y) = (tidy(x, unit), if what == What::Zero { 0.0 } else { tidy(y, unit) });
        if y.is_finite() && out.len() < MOST && !out.iter().any(|m| m.item == item && m.what == what && (m.x - x).abs() < step / 2.0) { out.push(Mark { what, x, y, item }); }
    };
    let zeros = |f: &mut dyn FnMut(f64) -> f64, values: &[f64], hit: &mut dyn FnMut(f64)| {
        // A function that is zero everywhere has no single zeros.
        if values.iter().filter(|v| **v == 0.0).count() > STEPS / 10 { return; }
        for i in 1..values.len() {
            let (a, b) = (values[i - 1], values[i]);
            if b == 0.0 { hit(at(i)); } else if a.is_finite() && b.is_finite() && a != 0.0 && (a < 0.0) != (b < 0.0) {
                let x = bisect(f, at(i - 1), at(i));
                // 1/x changes its sign without being zero.
                if f(x).abs() <= a.abs().max(b.abs()) { hit(x); }
            }
        }
    };
    let sampled: Vec<Vec<f64>> = curves.iter().map(|(_, f)| (0..=STEPS + 1).map(|i| f.at(at(i))).collect()).collect();
    for ((item, f), values) in curves.iter().zip(&sampled) {
        zeros(&mut |x| f.at(x), values, &mut |x| put(What::Zero, x, 0.0, *item));
        for w in 1..values.len() - 1 {
            let (a, b, c) = (values[w - 1], values[w], values[w + 1]);
            if !(a.is_finite() && b.is_finite() && c.is_finite()) { continue; }
            let size = (a - b).abs().max((c - b).abs());
            for (sign, what) in [(1.0, What::Low), (-1.0, What::High)] {
                if (a - b) * sign > 0.0 && (c - b) * sign >= 0.0 {
                    let x = lowest(&mut |x| sign * f.at(x), at(w - 1), at(w + 1));
                    let y = f.at(x);
                    // Next to a pole the values run away instead of turning, and rounding noise is no hill.
                    if (y - b).abs() <= size && size > 1e-12 * b.abs().max(1e-9) {
                        put(what, x, y, *item);
                        if y.abs() < size * 1e-6 { put(What::Zero, x, 0.0, *item); }
                    }
                }
            }
        }
        if from < 0.0 && to > 0.0 { put(What::Axis, 0.0, f.at(0.0), *item); }
    }
    for i in 0..curves.len() { for j in i + 1..curves.len() {
        let gap: Vec<f64> = sampled[i].iter().zip(&sampled[j]).map(|(a, b)| a - b).collect();
        let (f, g) = (&curves[i].1, &curves[j].1);
        zeros(&mut |x| f.at(x) - g.at(x), &gap, &mut |x| put(What::Cross, x, f.at(x), curves[i].0));
    } }
    out
}

impl Plot {
    pub fn new() -> Rc<Self> {
        let area = gtk::DrawingArea::builder().hexpand(true).vexpand(true).focusable(true).build();
        area.set_size_request(320, 260);
        area.update_property(&[gtk::accessible::Property::Label("Graph. Drag to move, scroll to change the size.")]);
        let this = Rc::new_cyclic(|me| Self { me: me.clone(), area: area.clone(), view: Cell::new(HOME), items: RefCell::default(), marks: RefCell::default(), pointer: Cell::default(), wait: RefCell::default(), found: RefCell::default() });
        area.set_draw_func(glib::clone!(#[weak] this, move |_, cr, w, h| this.draw(cr, f64::from(w), f64::from(h))));
        area.connect_resize(glib::clone!(#[weak] this, move |_, _, _| this.look_later()));

        let drag = gtk::GestureDrag::new();
        let start = Rc::new(Cell::new(HOME));
        drag.connect_drag_begin(glib::clone!(#[weak] this, #[strong] start, move |_, _, _| { start.set(this.view.get()); this.area.grab_focus(); }));
        drag.connect_drag_update(glib::clone!(#[weak] this, move |_, x, y| { let s = start.get(); this.show_view(View { cx: s.cx - x / s.scale, cy: s.cy + y / s.scale, ..s }); }));
        area.add_controller(drag);
        let wheel = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::VERTICAL);
        wheel.connect_scroll(glib::clone!(#[weak] this, #[upgrade_or] glib::Propagation::Proceed, move |_, _, dy| { this.zoom(1.2f64.powf(-dy), this.pointer.get()); glib::Propagation::Stop }));
        area.add_controller(wheel);
        let motion = gtk::EventControllerMotion::new();
        motion.connect_motion(glib::clone!(#[weak] this, move |_, x, y| { this.pointer.set(Some((x, y))); this.area.queue_draw(); }));
        motion.connect_leave(glib::clone!(#[weak] this, move |_| { this.pointer.set(None); this.area.queue_draw(); }));
        area.add_controller(motion);
        on_key(&area, glib::clone!(#[weak] this, #[upgrade_or] false, move |_, key, _| {
            let v = this.view.get();
            let step = 40.0 / v.scale;
            match key {
                gdk::Key::Left => this.show_view(View { cx: v.cx - step, ..v }), gdk::Key::Right => this.show_view(View { cx: v.cx + step, ..v }), gdk::Key::Up => this.show_view(View { cy: v.cy + step, ..v }), gdk::Key::Down => this.show_view(View { cy: v.cy - step, ..v }),
                gdk::Key::plus | gdk::Key::equal | gdk::Key::KP_Add => this.zoom(1.25, None), gdk::Key::minus | gdk::Key::KP_Subtract => this.zoom(0.8, None), gdk::Key::Home | gdk::Key::_0 => this.home(),
                _ => return false,
            }
            true
        }));
        this
    }

    pub fn home(&self) { self.show_view(HOME); }
    pub fn zoom(&self, by: f64, around: Option<(f64, f64)>) {
        let v = self.view.get();
        let scale = (v.scale * by).clamp(1e-7, 1e10);
        let (w, h) = (f64::from(self.area.width()), f64::from(self.area.height()));
        // The place under the pointer stays where it is.
        let (dx, dy) = around.map_or((0.0, 0.0), |(x, y)| (x - w / 2.0, h / 2.0 - y));
        self.show_view(View { cx: v.cx + dx / v.scale - dx / scale, cy: v.cy + dy / v.scale - dy / scale, scale });
    }
    fn show_view(&self, v: View) { self.view.set(v); self.area.queue_draw(); self.look_later(); }
    pub fn set(&self, items: Vec<Item>) { self.items.replace(items); self.marks.borrow_mut().clear(); self.area.queue_draw(); self.look_later(); }
    /// Called with the marks whenever they were searched again.
    pub fn on_found(&self, f: impl Fn(&[Mark]) + 'static) { self.found.replace(Some(Rc::new(f))); }

    fn look_later(&self) {
        // Not during every step of a movement.
        if let Some(id) = self.wait.take() { id.remove(); }
        let me = self.me.clone();
        let id = glib::timeout_add_local_once(std::time::Duration::from_millis(150), move || {
            let Some(this) = me.upgrade() else { return };
            this.wait.take();
            let half = f64::from(this.area.width()) / 2.0 / this.view.get().scale;
            if half <= 0.0 { return; }
            let curves: Vec<(usize, Code)> = this.items.borrow().iter().enumerate().filter_map(|(i, it)| if let Kind::Y(f) = &it.kind { Some((i, f.clone())) } else { None }).take(12).collect();
            let marks = interesting(&curves, this.view.get().cx - half, this.view.get().cx + half);
            if let Some(f) = this.found.borrow().clone() { f(&marks); }
            this.marks.replace(marks);
            this.area.queue_draw();
        });
        self.wait.replace(Some(id));
    }

    pub fn png(&self, path: &std::path::Path) -> Result<(), String> {
        let (w, h) = (self.area.width().max(320), self.area.height().max(260));
        let mut image = cairo::ImageSurface::create(cairo::Format::ARgb32, w * 2, h * 2).map_err(|e| e.to_string())?;
        {
            let cr = cairo::Context::new(&image).map_err(|e| e.to_string())?;
            cr.scale(2.0, 2.0);
            self.draw(&cr, f64::from(w), f64::from(h));
        }
        let stride = image.stride() as usize;
        let data = image.data().map_err(|e| e.to_string())?.to_vec();
        gdk::MemoryTexture::new(w * 2, h * 2, gdk::MemoryFormat::B8g8r8a8Premultiplied, &glib::Bytes::from_owned(data), stride).save_to_png(path).map_err(|e| e.to_string())
    }

    fn draw(&self, cr: &cairo::Context, w: f64, h: f64) {
        let v = self.view.get();
        let (px, py) = (|x: f64| w / 2.0 + (x - v.cx) * v.scale, |y: f64| h / 2.0 - (y - v.cy) * v.scale);
        let (ux, uy) = (|p: f64| v.cx + (p - w / 2.0) / v.scale, |p: f64| v.cy + (h / 2.0 - p) / v.scale);
        cr.set_source_rgb(0.02, 0.02, 0.02);
        let _ = cr.paint();
        cr.set_antialias(cairo::Antialias::Fast);

        // Grid and numbers.
        let step = nice(80.0 / v.scale);
        // Steps of 2 are divided into four, those of 1 and 5 into five.
        let fine = step / if (step / 10f64.powf(step.log10().floor()) - 2.0).abs() < 0.1 { 4.0 } else { 5.0 };
        for (gap, shade) in [(fine, 0.075), (step, 0.16)] {
            cr.set_source_rgb(shade, shade, shade * 0.95);
            cr.set_line_width(1.0);
            for i in (ux(0.0) / gap).ceil() as i64..=(ux(w) / gap).floor() as i64 { let x = px(i as f64 * gap).round() + 0.5; cr.move_to(x, 0.0); cr.line_to(x, h); }
            for i in (uy(h) / gap).ceil() as i64..=(uy(0.0) / gap).floor() as i64 { let y = py(i as f64 * gap).round() + 0.5; cr.move_to(0.0, y); cr.line_to(w, y); }
            let _ = cr.stroke();
        }
        cr.set_source_rgb(0.55, 0.53, 0.5);
        cr.set_line_width(1.5);
        cr.move_to(px(0.0), 0.0); cr.line_to(px(0.0), h); cr.move_to(0.0, py(0.0)); cr.line_to(w, py(0.0));
        let _ = cr.stroke();
        cr.select_font_face("Source Code Pro", cairo::FontSlant::Normal, cairo::FontWeight::Normal);
        cr.set_font_size(11.0);
        let write = |text: &str, x: f64, y: f64| {
            let width = cr.text_extents(text).map_or(0.0, |e| e.width());
            let x = (x - width / 2.0).clamp(3.0, (w - width - 3.0).max(3.0));
            cr.set_source_rgba(0.02, 0.02, 0.02, 0.8);
            cr.rectangle(x - 1.0, y - 9.0, width + 3.0, 12.0);
            let _ = cr.fill();
            cr.set_source_rgb(0.66, 0.63, 0.58);
            cr.move_to(x, y);
            let _ = cr.show_text(text);
        };
        let (line, column) = ((py(0.0) + 14.0).clamp(12.0, h - 5.0), px(0.0));
        for i in (ux(0.0) / step).ceil() as i64..=(ux(w) / step).floor() as i64 { if i != 0 { write(&show(i as f64 * step, 6), px(i as f64 * step), line); } }
        for i in (uy(h) / step).ceil() as i64..=(uy(0.0) / step).floor() as i64 {
            let text = show(i as f64 * step, 6);
            let width = cr.text_extents(&text).map_or(0.0, |e| e.width());
            write(&text, (column - width / 2.0 - 6.0).clamp(width / 2.0 + 4.0, w - width / 2.0 - 4.0), py(i as f64 * step) + if i == 0 { 14.0 } else { 4.0 });
        }

        let far = |p: f64| p.clamp(-1e5, 1e5);
        for it in self.items.borrow().iter() {
            let [r, g, b] = COLOURS[it.colour % COLOURS.len()];
            cr.set_source_rgb(r, g, b);
            cr.set_line_width(2.2);
            cr.set_line_join(cairo::LineJoin::Round);
            // One curve through places in the picture; a gap where there is no value, or a jump.
            let path = |length: f64, point: &mut dyn FnMut(f64) -> (f64, f64), value: &mut dyn FnMut(f64) -> f64, limit: f64| {
                let mut before: Option<(f64, f64, f64)> = None;
                let mut t = 0.0;
                while t <= length {
                    let (x, y) = point(t);
                    if x.is_finite() && y.is_finite() {
                        match before { Some((_, bx, by)) if (x - bx).abs() < limit && (y - by).abs() < limit || before.is_some_and(|b| !jumps(value, b.0, t, limit)) => cr.line_to(far(x), far(y)), _ => cr.move_to(far(x), far(y)) }
                        before = Some((t, x, y));
                    } else { before = None; }
                    t += 1.0;
                }
                let _ = cr.stroke();
            };
            match &it.kind {
                Kind::Y(f) => path(w, &mut |t| (t, py(f.at(ux(t)))), &mut |t| py(f.at(ux(t))), h),
                Kind::X(f) => path(h, &mut |t| (px(f.at(uy(t))), t), &mut |t| px(f.at(uy(t))), w),
                Kind::Polar(f, (from, to)) => { let a = |t: f64| from + (to - from) * t / 4000.0; path(4000.0, &mut |t| { let r = f.at(a(t)); (px(r * a(t).cos()), py(r * a(t).sin())) }, &mut |t| f.at(a(t)) * v.scale, w + h) }
                Kind::Param(fx, fy, (from, to)) => { let a = |t: f64| from + (to - from) * t / 2000.0; path(2000.0, &mut |t| (px(fx.at(a(t))), py(fy.at(a(t)))), &mut |t| (fx.at(a(t)) + fy.at(a(t))) * v.scale, w + h) }
                Kind::Points(all) => for (x, y) in all { cr.arc(far(px(*x)), far(py(*y)), 4.5, 0.0, std::f64::consts::TAU); let _ = cr.fill(); },
                Kind::Relation(sides, signs) => relation(cr, sides, signs, (w, h), &|x| ux(x), &|y| uy(y), [r, g, b]),
            }
        }

        // Points that matter, and the one under the pointer.
        let marks = self.marks.borrow();
        for m in marks.iter().filter(|m| m.what != What::Axis) { cr.set_source_rgb(0.5, 0.49, 0.47); cr.arc(far(px(m.x)), far(py(m.y)), 3.2, 0.0, std::f64::consts::TAU); let _ = cr.fill(); }
        let Some((mx, my)) = self.pointer.get() else { return };
        let near = |x: f64, y: f64| (px(x) - mx).hypot(py(y) - my);
        let mut best: Option<(f64, f64, f64, String, usize)> = None;
        for m in marks.iter() { let d = near(m.x, m.y); if d < 10.0 && best.as_ref().is_none_or(|b| d < b.0) { best = Some((d, m.x, m.y, format!("{} ", m.what.name()), self.items.borrow().get(m.item).map_or(0, |i| i.colour))); } }
        if best.is_none() {
            for it in self.items.borrow().iter() {
                let mut offer = |x: f64, y: f64| { let d = near(x, y); if d < 14.0 && best.as_ref().is_none_or(|b| d < b.0) { best = Some((d, x, y, String::new(), it.colour)); } };
                match &it.kind { Kind::Y(f) => offer(ux(mx), f.at(ux(mx))), Kind::X(f) => offer(f.at(uy(my)), uy(my)), Kind::Points(all) => for (x, y) in all { offer(*x, *y) }, _ => {} }
            }
        }
        let Some((_, x, y, name, colour)) = best else { return };
        let [r, g, b] = COLOURS[colour % COLOURS.len()];
        cr.set_source_rgb(r, g, b);
        cr.arc(px(x), py(y), 5.0, 0.0, std::f64::consts::TAU);
        let _ = cr.fill();
        // As many places as a pixel can tell apart.
        let round = |v2: f64| { let p = nice(1.0 / v.scale) / 10.0; show((v2 / p).round() * p, 10) };
        let text = if name.is_empty() { format!("({}, {})", round(x), round(y)) } else { format!("{name}({}, {})", show(x, 7), show(y, 7)) };
        let width = cr.text_extents(&text).map_or(80.0, |e| e.width());
        let (bx, by) = ((px(x) + 12.0).min(w - width - 16.0).max(4.0), (py(y) - 30.0).max(4.0));
        cr.set_source_rgb(0.13, 0.12, 0.1);
        cr.rectangle(bx, by, width + 12.0, 20.0);
        let _ = cr.fill_preserve();
        cr.set_source_rgb(r, g, b);
        cr.set_line_width(1.0);
        let _ = cr.stroke();
        cr.set_source_rgb(0.95, 0.94, 0.91);
        cr.move_to(bx + 6.0, by + 14.0);
        let _ = cr.show_text(&text);
    }
}

/// Equations and inequalities in x and y: the plane is searched in small squares.
fn relation(cr: &cairo::Context, sides: &[Code], signs: &[Cmp], (w, h): (f64, f64), ux: &dyn Fn(f64) -> f64, uy: &dyn Fn(f64) -> f64, [r, g, b]: [f64; 3]) {
    const CELL: f64 = 4.0;
    let (nx, ny) = ((w / CELL).ceil() as usize + 1, (h / CELL).ceil() as usize + 1);
    let mut stack = Vec::with_capacity(8);
    let mut value = |c: &Code, x: f64, y: f64| { stack.clear(); stack.push(x); stack.push(y); c.eval(&mut stack) };
    let grids: Vec<Vec<f64>> = sides.iter().map(|c| (0..ny).flat_map(|j| (0..nx).map(move |i| (i, j))).map(|(i, j)| value(c, ux(i as f64 * CELL), uy(j as f64 * CELL))).collect()).collect();
    if signs.iter().any(|s| *s != Cmp::Eq) {
        cr.set_source_rgba(r, g, b, 0.22);
        for j in 0..ny {
            let mut from = None;
            for i in 0..=nx {
                let inside = i < nx && signs.iter().enumerate().all(|(k, s)| s.holds(grids[k][j * nx + i], grids[k + 1][j * nx + i]));
                match (inside, from) { (true, None) => from = Some(i), (false, Some(f)) => { cr.rectangle((f as f64 - 0.5) * CELL, (j as f64 - 0.5) * CELL, (i - f) as f64 * CELL, CELL); from = None; } _ => {} }
            }
        }
        let _ = cr.fill();
    }
    cr.set_source_rgb(r, g, b);
    for (k, sign) in signs.iter().enumerate() {
        if matches!(sign, Cmp::Lt | Cmp::Gt) { cr.set_dash(&[6.0, 4.0], 0.0); }
        // Where the difference of two neighbours changes its sign, the line passes through a square (marching squares).
        let d = |i: usize, j: usize| grids[k][j * nx + i] - grids[k + 1][j * nx + i];
        for j in 0..ny - 1 { for i in 0..nx - 1 {
            let c = [d(i, j), d(i + 1, j), d(i + 1, j + 1), d(i, j + 1)];
            if c.iter().any(|v| !v.is_finite()) { continue; }
            let corner = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)];
            let size = c.iter().fold(0.0f64, |m, v| m.max(v.abs()));
            let mut cuts: [(f64, f64); 4] = [(0.0, 0.0); 4];
            let mut n = 0;
            for e in 0..4 {
                let (a, b) = (c[e], c[(e + 1) % 4]);
                if (a < 0.0) != (b < 0.0) { let t = a / (a - b); let (p, q) = (corner[e], corner[(e + 1) % 4]); cuts[n] = ((i as f64 + p.0 + (q.0 - p.0) * t) * CELL, (j as f64 + p.1 + (q.1 - p.1) * t) * CELL); n += 1; }
            }
            if n < 2 { continue; }
            // At a pole the sign changes too, but the value in the middle is larger than at the corners.
            let middle = { let (x, y) = (ux((i as f64 + 0.5) * CELL), uy((j as f64 + 0.5) * CELL)); value(&sides[k], x, y) - value(&sides[k + 1], x, y) };
            if !middle.is_finite() || middle.abs() > size { continue; }
            for p in cuts[..n].chunks_exact(2) { cr.move_to(p[0].0, p[0].1); cr.line_to(p[1].0, p[1].1); }
        } }
        let _ = cr.stroke();
        cr.set_dash(&[], 0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::expr::{Angle, Scope, read};

    fn code(t: &str) -> Code { Scope::new(Angle::Rad).compile(&read(t, &|_| false).unwrap().sides[0], &["x".into()]).unwrap() }
    fn found(t: &[&str]) -> Vec<(What, String, String)> { interesting(&t.iter().enumerate().map(|(i, t)| (i, code(t))).collect::<Vec<_>>(), -10.0, 10.0).iter().map(|m| (m.what, show(m.x, 6), show(m.y, 6))).collect() }

    #[test]
    fn finds_what_matters() {
        let s = |w: What, x: &str, y: &str| (w, x.to_string(), y.to_string());
        assert_eq!(found(&["x^2-4"]), [s(What::Zero, "−2", "0"), s(What::Zero, "2", "0"), s(What::Low, "0", "−4"), s(What::Axis, "0", "−4")]);
        // Touching the axis is a zero as well.
        assert!(found(&["(x-3)^2"]).contains(&s(What::Zero, "3", "0")));
        // Poles are neither zeros nor turning points.
        assert_eq!(found(&["1/x"]), []);
        assert_eq!(found(&["1/x^2"]), []);
        assert!(found(&["tan x"]).iter().all(|m| m.0 == What::Zero || m.0 == What::Axis));
        assert_eq!(found(&["x", "2-x"]).into_iter().filter(|m| m.0 == What::Cross).collect::<Vec<_>>(), [s(What::Cross, "1", "1")]);
        assert_eq!(found(&["5"]), [s(What::Axis, "0", "5")]);
        assert_eq!(found(&["0x"]), [s(What::Axis, "0", "0")]);
        assert_eq!(found(&["sin x"]).iter().filter(|m| m.0 == What::High).count(), 3);
    }

    #[test]
    fn tells_jumps_from_steep_places() {
        assert!(jumps(&mut |x| 1.0 / x, -0.1, 0.13, 10.0));
        assert!(jumps(&mut |x: f64| x.floor() * 100.0, 0.5, 1.4, 10.0));
        assert!(!jumps(&mut |x: f64| x.powi(9), 1.0, 3.0, 10.0));
    }

    #[test]
    fn grid_steps() { assert_eq!([0.3, 1.0, 1.5, 30.0, 700.0].map(nice), [0.5, 1.0, 2.0, 50.0, 1000.0]); }
}
