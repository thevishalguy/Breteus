//! `org.freedesktop.Notifications`: toasts plus the history shown in the notification center.
use breteus_ui::{gtk, gtk::{gdk, gio, glib, prelude::*}, *};
use gtk4_layer_shell::{Edge, Layer, LayerShell};
use std::{cell::{Cell, RefCell}, collections::HashMap, rc::Rc};

const XML: &str = r#"<node><interface name="org.freedesktop.Notifications">
<method name="Notify"><arg type="s" direction="in"/><arg type="u" direction="in"/><arg type="s" direction="in"/><arg type="s" direction="in"/><arg type="s" direction="in"/><arg type="as" direction="in"/><arg type="a{sv}" direction="in"/><arg type="i" direction="in"/><arg type="u" direction="out"/></method>
<method name="CloseNotification"><arg type="u" direction="in"/></method>
<method name="GetCapabilities"><arg type="as" direction="out"/></method>
<method name="GetServerInformation"><arg type="s" direction="out"/><arg type="s" direction="out"/><arg type="s" direction="out"/><arg type="s" direction="out"/></method>
<signal name="NotificationClosed"><arg type="u"/><arg type="u"/></signal><signal name="ActionInvoked"><arg type="u"/><arg type="s"/></signal>
</interface></node>"#;
const PATH: &str = "/org/freedesktop/Notifications";
const HISTORY: usize = 50;

#[derive(Clone)]
pub struct Note { id: u32, app: String, summary: String, body: String, time: String, actions: Vec<(String, String)>, open: Option<Rc<dyn Fn()>> }

pub struct Notifier {
    toasts: gtk::Window, stack: gtk::Box, history: RefCell<Vec<Note>>, next: Cell<u32>, shown: RefCell<HashMap<u32, gtk::Box>>,
    bus: RefCell<Option<gio::DBusConnection>>, changed: RefCell<Vec<Rc<dyn Fn(usize)>>>,
}

impl Notifier {
    pub fn new(app: &gtk::Application) -> Rc<Self> {
        let toasts = gtk::Window::builder().application(app).css_classes(["clear"]).build();
        toasts.init_layer_shell();
        toasts.set_layer(Layer::Overlay);
        toasts.set_namespace(Some("breteus-toasts"));
        for e in [Edge::Top, Edge::Right] { toasts.set_anchor(e, true); toasts.set_margin(e, 16); }
        let stack = vbox!(8;);
        toasts.set_child(Some(&stack));
        let this = Rc::new(Self { toasts, stack, history: RefCell::default(), next: Cell::new(1), shown: RefCell::default(), bus: RefCell::default(), changed: RefCell::default() });
        // Focus Mode also clears what is on the screen at that moment.
        on_config(glib::clone!(#[weak] this, move |c| if c.session.do_not_disturb {
            let quiet: Vec<u32> = this.shown.borrow().iter().filter(|(_, card)| card.widget_name() != "urgent").map(|(id, _)| *id).collect();
            for id in quiet { this.hide_toast(id); }
        }));
        let weak = Rc::downgrade(&this);
        gio::bus_own_name(gio::BusType::Session, "org.freedesktop.Notifications", gio::BusNameOwnerFlags::NONE, move |bus, _| {
            let Some(this) = weak.upgrade() else { return };
            let node = gio::DBusNodeInfo::for_xml(XML).expect("valid introspection XML");
            let iface = node.lookup_interface("org.freedesktop.Notifications").expect("declared above");
            this.bus.replace(Some(bus.clone()));
            let id = bus.register_object(PATH, &iface).method_call(move |_, _, _, _, method, params, call| match method {
                "Notify" => call.return_value(Some(&(this.receive(&params),).to_variant())),
                "CloseNotification" => { if let Some(id) = params.child_value(0).get() { this.dismiss(id, 3); } call.return_value(None) }
                "GetCapabilities" => call.return_value(Some(&(vec!["body", "actions", "persistence"],).to_variant())),
                _ => call.return_value(Some(&("Breteus", "Breteus", env!("CARGO_PKG_VERSION"), "1.2").to_variant())),
            }).build();
            if let Err(e) = id { eprintln!("notifications: {e}"); }
        }, |_, _| {}, |_, _| eprintln!("notifications: another service owns the name"));
        this
    }

    pub fn on_change(&self, f: impl Fn(usize) + 'static) { f(self.history.borrow().len()); self.changed.borrow_mut().push(Rc::new(f)); }
    fn emit_change(&self) { let n = self.history.borrow().len(); for f in self.changed.borrow().iter() { f(n); } }

    fn receive(self: &Rc<Self>, p: &glib::Variant) -> u32 {
        let text = |i| p.child_value(i).str().unwrap_or_default().to_string();
        let replaces: u32 = p.child_value(1).get().unwrap_or(0);
        let raw: Vec<String> = p.child_value(5).get().unwrap_or_default();
        let hints = glib::VariantDict::new(Some(&p.child_value(6)));
        let urgent = hints.lookup::<u8>("urgency").ok().flatten() == Some(2);
        let timeout: i32 = p.child_value(7).get().unwrap_or(-1);
        let body = text(4);
        // Apps may send Pango markup; show its text only.
        let body = gtk::pango::parse_markup(&body, '\0').map(|(_, t, _)| t.to_string()).unwrap_or(body);
        let note = Note { id: if replaces > 0 { replaces } else { self.take_id() }, app: text(0), summary: text(3), body, time: now(),
            actions: raw.chunks_exact(2).map(|c| (c[0].clone(), c[1].clone())).collect(),
            // From Breteus' own apps that end before the notification is clicked.
            open: hints.lookup::<String>("x-breteus-open").ok().flatten().map(|path| Rc::new(move || crate::start::open_path(std::path::Path::new(&path))) as Rc<dyn Fn()>) };
        self.add(note, urgent, timeout)
    }

    /// Notification from the shell itself, with an action to run on click.
    pub fn post(self: &Rc<Self>, summary: &str, body: &str, open: impl Fn() + 'static) {
        let note = Note { id: self.take_id(), app: "Breteus".into(), summary: summary.into(), body: body.into(), time: now(), actions: Vec::new(), open: Some(Rc::new(open)) };
        self.add(note, false, -1);
    }

    fn take_id(&self) -> u32 { let id = self.next.get(); self.next.set(id.checked_add(1).unwrap_or(1)); id }

    fn add(self: &Rc<Self>, note: Note, urgent: bool, timeout: i32) -> u32 {
        let id = note.id;
        { let mut h = self.history.borrow_mut(); h.retain(|n| n.id != id); h.insert(0, note.clone()); h.truncate(HISTORY); }
        self.emit_change();
        self.hide_toast(id);
        if config().session.do_not_disturb && !urgent { return id; }
        let card = self.card(&note);
        card.add_css_class("reveal");
        if urgent { card.set_widget_name("urgent"); }
        self.stack.prepend(&card);
        self.shown.borrow_mut().insert(id, card.clone());
        self.toasts.present();
        if !urgent && timeout != 0 {
            let ms = if timeout < 0 { 6000 } else { timeout.clamp(1000, 60_000) } as u64;
            let this = self.clone();
            glib::timeout_add_local_once(std::time::Duration::from_millis(ms), move || {
                if this.shown.borrow().get(&id) == Some(&card) { this.hide_toast(id); this.signal("NotificationClosed", (id, 1u32).to_variant()); }
            });
        }
        id
    }

    fn hide_toast(&self, id: u32) {
        if let Some(card) = self.shown.borrow_mut().remove(&id) { self.stack.remove(&card); }
        if self.shown.borrow().is_empty() { self.toasts.set_visible(false); }
    }
    pub fn dismiss(&self, id: u32, reason: u32) {
        self.hide_toast(id);
        self.history.borrow_mut().retain(|n| n.id != id);
        self.emit_change();
        self.signal("NotificationClosed", (id, reason).to_variant());
    }
    pub fn clear(&self) { let ids: Vec<u32> = self.history.borrow().iter().map(|n| n.id).collect(); for id in ids { self.dismiss(id, 2); } }
    fn signal(&self, name: &str, args: glib::Variant) {
        if let Some(bus) = &*self.bus.borrow() { let _ = bus.emit_signal(None, PATH, "org.freedesktop.Notifications", name, Some(&args)); }
    }

    pub fn list(self: &Rc<Self>) -> Vec<gtk::Box> { self.history.borrow().iter().map(|n| self.card(n)).collect() }

    fn card(self: &Rc<Self>, note: &Note) -> gtk::Box {
        let id = note.id;
        let close = icon_button("close", "Dismiss");
        close.add_css_class("flat");
        close.connect_clicked(glib::clone!(#[strong(rename_to = this)] self, move |_| this.dismiss(id, 2)));
        let card = vbox!(4; hbox!(8; expand(ellipsized(&note.app, &["mono", "accent-text"])), label(&note.time, &["mono", "muted"]), close), wrapped(&note.summary, &["title"]));
        if !note.body.is_empty() {
            let body = wrapped(&note.body, &["body-sm", "muted"]);
            body.set_lines(6);
            body.set_ellipsize(gtk::pango::EllipsizeMode::End);
            card.append(&body);
        }
        let visible: Vec<_> = note.actions.iter().filter(|(key, _)| key != "default").collect();
        if !visible.is_empty() {
            let row = hbox!(8;);
            row.set_halign(gtk::Align::End);
            for (key, text) in visible {
                let b = button(text, &[]);
                b.connect_clicked(glib::clone!(#[strong(rename_to = this)] self, #[strong] key, move |_| { this.signal("ActionInvoked", (id, &key).to_variant()); this.dismiss(id, 2); }));
                row.append(&b);
            }
            card.append(&row);
        }
        let has_default = note.actions.iter().any(|(k, _)| k == "default");
        if has_default || note.open.is_some() {
            card.set_cursor(gdk::Cursor::from_name("pointer", None).as_ref());
            let click = gtk::GestureClick::new();
            click.connect_released(glib::clone!(#[strong(rename_to = this)] self, #[strong(rename_to = open)] note.open, move |_, _, _, _| {
                if let Some(open) = &open { open(); } else { this.signal("ActionInvoked", (id, "default").to_variant()); }
                this.dismiss(id, 2);
            }));
            card.add_controller(click);
        }
        card.set_size_request(340, -1);
        card.add_css_class("card");
        card
    }
}

fn now() -> String { glib::DateTime::now_local().ok().and_then(|t| t.format("%H:%M").ok()).unwrap_or_default().into() }
