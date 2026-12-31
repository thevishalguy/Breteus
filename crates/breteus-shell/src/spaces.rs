//! The workspace view: one card per workspace and one for a new one. Opened from the taskbar, the top bar or with Super+Tab.
use crate::{Overlay, Shell, overlay, windows::Workspace};
use breteus_config::{Config, MAX_WORKSPACES};
use breteus_ui::{gtk, gtk::{gdk, gio, glib, prelude::*}, *};
use std::{cell::RefCell, rc::Rc};

pub struct Spaces { pub overlay: Overlay, cards: gtk::Box, new: gtk::Button, heading: gtk::Label,
    /// What each workspace looked like when this view was last opened on it.
    pictures: RefCell<Vec<Option<gdk::Texture>>> }

/// Size of the pictures: as large as fits for this many workspaces, in the shape of the screen.
fn card_size(count: usize) -> (i32, i32) {
    let screen = monitors().first().map_or((1280, 800), |m| (m.geometry().width().max(1), m.geometry().height().max(1)));
    // The panel's edges and the card for a new one take 240 px, the edges of each card 38.
    let width = ((screen.0 - 240) / count.max(1) as i32 - 38).clamp(80, 200);
    (width, width * screen.1 / screen.0)
}

fn set_count(count: u32) {
    if let Err(e) = Config::update(|c| c.session.workspaces = count) { alert(None, "Could not save the workspaces", &e.to_string()); }
    reload_config();
}

/// Where the user is after a workspace is gone: its windows join the one before it, the first one's join the second.
fn after_removal(removed: usize, current: usize) -> usize { if current >= removed.max(1) { current - 1 } else { current } }

pub fn create(shell: &Shell) {
    let count = shell.workspaces.borrow().len() as u32;
    if count < MAX_WORKSPACES { set_count(count + 1); }
}

/// `index` counts from 0. No window is closed: they move to the workspace beside it.
pub fn remove(shell: &Shell, index: usize) {
    let list = shell.workspaces.borrow().clone();
    if list.len() < 2 || index >= list.len() { return; }
    let moved = match &*shell.keys.borrow() { Some(k) => k.move_down(index.max(1) as u32 + 1).map_err(|e| e.to_string()), None => Err("The compositor does not allow it.".into()) };
    if let Err(e) = moved { return alert(None, "The workspace was not removed", &e); }
    let current = list.iter().position(|w| w.active).unwrap_or(0);
    let next = after_removal(index, current);
    if next != current { list[next].activate(); }
    let mut pictures = shell.spaces.pictures.borrow_mut();
    if index < pictures.len() { pictures.remove(index); }
    drop(pictures);
    set_count(list.len() as u32 - 1);
}

impl Spaces {
    pub fn new(app: &gtk::Application) -> Rc<Self> {
        let cards = hbox!(12;);
        let strip = gtk::ScrolledWindow::builder().child(&cards).vscrollbar_policy(gtk::PolicyType::Never).propagate_natural_width(true).propagate_natural_height(true).build();
        let heading = label("Workspaces", &["title"]);
        let plus = vbox!(8; icon("add", 32), { let l = label("New", &["body-sm"]); l.set_xalign(0.5); l });
        plus.first_child().expect("just added").set_vexpand(true);
        let new = gtk::Button::builder().child(&plus).css_classes(["card"]).width_request(110).tooltip_text("New workspace (Ctrl+Super+D)").build();
        new.update_property(&[gtk::accessible::Property::Label("New workspace")]);
        new.connect_clicked(glib::clone!(#[weak] app, move |_| app.activate_action("add-workspace", None)));
        let panel = vbox!(12; heading, hbox!(12; strip, new));
        panel.set_css_classes(&["panel", "low", "auth", "reveal"]);
        Rc::new(Self { overlay: overlay(app, "breteus-workspaces", &panel, gtk::Align::Center), cards, new, heading, pictures: RefCell::default() })
    }

    /// Takes a small picture of the screen first, as this view would cover it.
    pub fn open(self: &Rc<Self>, shell: &Rc<Shell>) {
        let screen = monitors().first().and_then(|m| m.connector());
        let shell = shell.clone();
        background(move || {
            // Uncompressed and in full size: grim takes ten times as long when it has to scale.
            let out = std::process::Command::new("grim").args(["-t", "ppm", "-o", &screen?, "-"]).output().ok()?;
            shrink(&out.stdout, 200)
        }, move |picture: Option<(i32, i32, Vec<u8>)>| {
            let this = &shell.spaces;
            let current = shell.workspaces.borrow().iter().position(|w| w.active).unwrap_or(0);
            if let Some(p) = picture.map(|(w, h, d)| gdk::MemoryTexture::new(w, h, gdk::MemoryFormat::R8g8b8, &glib::Bytes::from_owned(d), w as usize * 3).upcast()) {
                let mut all = this.pictures.borrow_mut();
                if all.len() <= current { all.resize(current + 1, None); }
                all[current] = Some(p);
            }
            this.fill(&shell);
            this.overlay.window.present();
            this.focus_current(current);
        });
    }

    fn focus_current(&self, current: usize) {
        let mut at = self.cards.first_child();
        for _ in 0..current { at = at.and_then(|c| c.next_sibling()); }
        if let Some(card) = at { card.child_focus(gtk::DirectionType::TabForward); }
    }

    pub fn fill(&self, shell: &Rc<Shell>) {
        clear_box(&self.cards);
        let list = shell.workspaces.borrow();
        self.heading.set_text(if list.len() == 1 { "1 workspace" } else { "Workspaces" });
        for (i, w) in list.iter().enumerate() { self.cards.append(&self.card(shell, i, w, list.len())); }
        self.new.set_visible((list.len() as u32) < MAX_WORKSPACES);
    }

    fn card(&self, shell: &Rc<Shell>, i: usize, w: &Workspace, count: usize) -> gtk::Overlay {
        let name = format!("Workspace {}", i + 1);
        let view: gtk::Widget = match self.pictures.borrow().get(i).cloned().flatten() {
            // On top of an empty box, as a picture on its own insists on its natural size.
            Some(t) => { let o = gtk::Overlay::builder().child(&hbox!(0;)).build(); o.add_overlay(&gtk::Picture::builder().paintable(&t).content_fit(gtk::ContentFit::Cover).can_shrink(true).build()); o.upcast() }
            // Never opened from here yet.
            None => icon("desktop_windows", 32).upcast(),
        };
        let size = card_size(count);
        view.set_size_request(size.0, size.1);
        let title = label(&name, &["body-sm"]);
        title.set_xalign(0.5);
        let open = gtk::Button::builder().child(&vbox!(8; view, title)).css_classes(if w.active { vec!["card", "selected"] } else { vec!["card"] }).build();
        open.update_property(&[gtk::accessible::Property::Label(&name)]);
        open.connect_clicked(glib::clone!(#[strong] w, #[weak(rename_to = o)] self.overlay.window, move |_| { o.set_visible(false); w.activate(); }));
        let card = gtk::Overlay::builder().child(&open).build();
        if count > 1 {
            let close = icon_button("close", &format!("Remove workspace {}", i + 1));
            close.set_halign(gtk::Align::End);
            close.set_valign(gtk::Align::Start);
            close.connect_clicked(glib::clone!(#[weak] shell, move |_| remove(&shell, i)));
            card.add_overlay(&close);
            on_key(&card, glib::clone!(#[weak] shell, #[upgrade_or] false, move |_, key, _| { let del = key == gdk::Key::Delete; if del { remove(&shell, i); } del }));
        }
        card
    }
}

/// Shrink what grim writes, `P6\nWIDTH HEIGHT\n255\n` and the pixels, to a width by averaging blocks.
fn shrink(ppm: &[u8], width: usize) -> Option<(i32, i32, Vec<u8>)> {
    let mut parts = ppm.splitn(4, |b| *b == b'\n');
    if parts.next()? != b"P6" { return None; }
    let (w, h) = std::str::from_utf8(parts.next()?).ok()?.split_once(' ')?;
    let (w, h): (usize, usize) = (w.parse().ok()?, h.parse().ok()?);
    let data = parts.nth(1)?;
    if data.len() != w * h * 3 || w == 0 || h == 0 { return None; }
    let width = width.min(w);
    let height = (h * width / w).max(1);
    let mut out = Vec::with_capacity(width * height * 3);
    for y in 0..height {
        let rows = y * h / height..((y + 1) * h / height);
        for x in 0..width {
            let columns = x * w / width..(x + 1) * w / width;
            let mut sum = [0u32; 3];
            for r in rows.clone() { for p in data[(r * w + columns.start) * 3..(r * w + columns.end) * 3].chunks_exact(3) { for i in 0..3 { sum[i] += u32::from(p[i]); } } }
            out.extend(sum.map(|s| (s / (rows.len() * columns.len()) as u32) as u8));
        }
    }
    Some((width as i32, height as i32, out))
}

/// The button for the taskbar and the one for the top bar.
pub fn opener(shell: &Rc<Shell>, child: &impl IsA<gtk::Widget>) -> gtk::Button {
    let b = gtk::Button::builder().child(child).css_classes(["tray"]).valign(gtk::Align::Center).tooltip_text("Workspaces (Super+Tab)").build();
    b.update_property(&[gtk::accessible::Property::Label("Workspaces")]);
    b.connect_clicked(glib::clone!(#[weak] shell, move |_| shell.toggle("workspaces")));
    b
}

pub fn actions(shell: &Rc<Shell>, app: &gtk::Application) {
    let add = |name: &str, run: fn(&Rc<Shell>)| { let a = gio::SimpleAction::new(name, None); a.connect_activate(glib::clone!(#[strong] shell, move |_, _| run(&shell))); app.add_action(&a); };
    add("add-workspace", |s| create(s));
    // As on Windows, the key also goes to the new workspace.
    add("new-workspace", |s| {
        let count = s.workspaces.borrow().len();
        create(s);
        let tries = std::cell::Cell::new(0);
        glib::timeout_add_local(std::time::Duration::from_millis(100), glib::clone!(#[weak] s, #[upgrade_or] glib::ControlFlow::Break, move || {
            if let Some(w) = s.workspaces.borrow().get(count) { w.activate(); return glib::ControlFlow::Break; }
            tries.set(tries.get() + 1);
            if tries.get() < 30 { glib::ControlFlow::Continue } else { glib::ControlFlow::Break }
        }));
    });
    add("close-workspace", |s| { let at = s.workspaces.borrow().iter().position(|w| w.active); if let Some(i) = at { remove(s, i); } });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stays_where_the_windows_go() {
        // Four workspaces; the third is removed.
        assert_eq!([0, 1, 2, 3].map(|now| after_removal(2, now)), [0, 1, 1, 2]);
        assert_eq!([0, 1, 2].map(|now| after_removal(0, now)), [0, 0, 1]);
    }

    #[test]
    fn shrinks_grims_pictures() {
        assert_eq!(shrink(b"P6\n4 2\n255\n\0\0\0\x02\x02\x02\x64\x64\x64\x64\x64\x64\x04\x04\x04\x02\x02\x02\x64\x64\x64\x64\x64\x64", 2), Some((2, 1, vec![2, 2, 2, 100, 100, 100])));
        assert!(shrink(b"P6\n2 1\n255\nabcde", 1).is_none() && shrink(b"P5\n1 1\n255\nabc", 1).is_none() && shrink(b"", 1).is_none());
    }
}
