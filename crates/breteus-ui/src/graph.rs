//! A figure over time, as Task Manager and the Game Bar draw it.
use crate::*;
use breteus_ipc::HISTORY_SPAN;
use std::collections::VecDeque;

const POINTS: usize = 60;

pub type Show = fn(f64) -> String;
pub fn as_percent(v: f64) -> String { format!("{v:.0}%") }
pub fn as_rate(v: f64) -> String { format!("{}/s", bytes(v as u64)) }

/// `live` is the last minute, one value a second. `past` holds (place from 0 to 1, value) for the last half hour while that is shown.
#[derive(Default)]
struct Data { live: VecDeque<f64>, past: Option<Vec<(f64, f64)>> }
impl Data {
    fn points(&self) -> Vec<(f64, f64)> { self.past.clone().unwrap_or_else(|| self.live.iter().enumerate().map(|(i, v)| (i as f64 / (POINTS - 1) as f64, *v)).collect()) }
}
/// "12:30 ago" for a place on the time axis.
fn ago(x: f64, span: f64) -> String { let s = ((1.0 - x) * span).round() as i64; if s < 60 { format!("{s} s ago") } else { format!("{}:{:02} ago", s / 60, s % 60) } }

pub struct Graph { pub root: gtk::Box, value: gtk::Label, area: gtk::DrawingArea, data: Rc<RefCell<Data>> }

impl Graph {
    /// `max` 0 scales to the largest recent value.
    pub fn new(title: &str, max: f64, height: i32, show: Show) -> Self {
        let data = Rc::new(RefCell::new(Data { live: VecDeque::from(vec![0.0; POINTS]), past: None }));
        let area = gtk::DrawingArea::builder().content_height(height).hexpand(true).has_tooltip(true).build();
        area.set_draw_func(glib::clone!(#[strong] data, move |_, cr, w, h| {
            let (w, h) = (w as f64, h as f64);
            let points = data.borrow().points();
            let top = if max > 0.0 { max } else { points.iter().map(|p| p.1).fold(1.0, f64::max) * 1.15 };
            let set = |hex: &str, a: f64| { let c = gdk::RGBA::parse(hex).unwrap_or(gdk::RGBA::WHITE); cr.set_source_rgba(c.red() as f64, c.green() as f64, c.blue() as f64, a); };
            cr.set_line_width(1.0);
            set("#2C2823", 1.0);
            for i in 1..4 { let y = (h * i as f64 / 4.0).round() + 0.5; cr.move_to(0.0, y); cr.line_to(w, y); }
            let _ = cr.stroke();
            let (Some(first), Some(last)) = (points.first(), points.last()) else { return };
            let at = |p: &(f64, f64)| (w * p.0, h - 1.0 - (p.1 / top).clamp(0.0, 1.0) * (h - 2.0));
            let accent = config().appearance.accent.clone();
            cr.move_to(w * first.0, h);
            for p in &points { let (x, y) = at(p); cr.line_to(x, y); }
            cr.line_to(w * last.0, h);
            set(&accent, 0.18);
            let _ = cr.fill();
            for (i, p) in points.iter().enumerate() { let (x, y) = at(p); if i == 0 { cr.move_to(x, y) } else { cr.line_to(x, y) } }
            cr.set_line_width(1.5);
            set(&accent, 1.0);
            let _ = cr.stroke();
        }));
        // Pointing at the graph reads the value there.
        area.connect_query_tooltip(glib::clone!(#[strong] data, move |a, x, _, _, tip| {
            let d = data.borrow();
            let x = x as f64 / a.width().max(1) as f64;
            let Some(p) = d.points().into_iter().min_by(|a, b| (a.0 - x).abs().total_cmp(&(b.0 - x).abs())) else { return false };
            tip.set_text(Some(&format!("{} · {}", show(p.1), ago(p.0, if d.past.is_some() { HISTORY_SPAN as f64 } else { (POINTS - 1) as f64 }))));
            true
        }));
        let value = label("", &["mono"]);
        let root = vbox!(8; hbox!(8; expand(ellipsized(title, &["mono", "muted"])), value), area);
        root.add_css_class("card");
        Self { root, value, area, data }
    }
    pub fn push(&self, v: f64, text: &str) {
        let mut d = self.data.borrow_mut();
        d.live.pop_front();
        d.live.push_back(v);
        drop(d);
        self.value.set_text(text);
        self.area.update_property(&[gtk::accessible::Property::Label(text)]);
        self.area.queue_draw();
    }
    pub fn past(&self, points: Option<Vec<(f64, f64)>>) { self.data.borrow_mut().past = points; self.area.queue_draw(); }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_on_the_time_axis() { assert_eq!((ago(1.0, 59.0), ago(0.0, 1800.0)), ("0 s ago".into(), "30:00 ago".into())); }
}
