//! Control center (quick settings) and the calendar with notification history.
use crate::{Overlay, notify::Notifier, overlay, system};
use breteus_config::Config;
use breteus_ui::{gtk, gtk::{glib, prelude::*}, *};
use std::{cell::Cell, rc::Rc};

pub struct Center { pub quick: Overlay, pub day: Overlay, refresh: Rc<dyn Fn()>, notes: Rc<Notifier>, list: gtk::Box, calendar: gtk::Calendar }

struct Tile { root: gtk::Button, state: gtk::Label, detail: gtk::Label }
fn tile(name: &str, title: &str) -> Tile {
    let (state, detail) = (label("", &["mono"]), ellipsized("", &["mono", "muted"]));
    let root = gtk::Button::builder().css_classes(["card"]).hexpand(true)
        .child(&vbox!(4; hbox!(8; { let i = expand(icon(name, 20)); i.set_halign(gtk::Align::Start); i }, state), label(title, &[]), detail)).build();
    Tile { root, state, detail }
}
impl Tile {
    fn set(&self, on: bool, detail: &str) {
        self.state.set_text(if on { "ON" } else { "OFF" });
        self.state.set_css_classes(if on { &["mono", "success-text"] } else { &["mono", "muted"] });
        if on { self.root.add_css_class("selected") } else { self.root.remove_css_class("selected") }
        self.detail.set_text(detail);
    }
}

#[derive(Default)]
struct Snapshot { wifi: Option<bool>, network: system::Network, bluetooth: Option<bool>, volume: Option<(f64, bool)>, brightness: Option<f64>, profile: String }

fn snapshot() -> Snapshot {
    let has_wifi = breteus_ui::run(&["nmcli", "-t", "-f", "TYPE", "device"]).is_ok_and(|o| o.lines().any(|l| l == "wifi"));
    Snapshot {
        wifi: has_wifi.then(|| breteus_ui::run(&["nmcli", "radio", "wifi"]).is_ok_and(|o| o.trim() == "enabled")),
        network: system::network(),
        bluetooth: std::fs::read_dir("/sys/class/bluetooth").ok().and_then(|mut d| d.next())
            .map(|_| breteus_ui::run(&["bluetoothctl", "show"]).is_ok_and(|o| o.contains("Powered: yes"))),
        volume: system::volume(), brightness: system::brightness(),
        profile: std::fs::read_to_string(breteus_ipc::POWER_PROFILE).unwrap_or_else(|_| "balanced".into()),
    }
}

/// Labelled slider that ignores its own programmatic updates.
fn slider(name: &str, title: &str, apply: impl Fn(f64) + 'static) -> (gtk::Box, Rc<dyn Fn(f64)>) {
    let scale = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, 100.0, 1.0);
    scale.update_property(&[gtk::accessible::Property::Label(title)]);
    let value = label("", &["mono"]);
    let quiet = Rc::new(Cell::new(false));
    let pending = Rc::new(Cell::new(false));
    let apply = Rc::new(apply);
    scale.connect_value_changed(glib::clone!(#[weak] value, #[strong] quiet, move |s| {
        value.set_text(&format!("{:.0}%", s.value()));
        if quiet.get() || pending.replace(true) { return; }
        // Dragging fires far faster than the mixer needs.
        glib::timeout_add_local_once(std::time::Duration::from_millis(60), glib::clone!(#[weak] s, #[strong] pending, #[strong] apply, move || { pending.set(false); apply(s.value()); }));
    }));
    let set = glib::clone!(#[weak] scale, move |v: f64| { quiet.set(true); scale.set_value(v * 100.0); quiet.set(false); });
    (vbox!(4; hbox!(4; icon(name, 16), expand(label(title, &["mono", "muted"])), value), scale), Rc::new(set))
}

impl Center {
    pub fn new(app: &gtk::Application, notes: &Rc<Notifier>) -> Rc<Self> {
        let (wifi, bt, focus, night) = (tile("wifi", "Wi-Fi"), tile("bluetooth", "Bluetooth"), tile("do_not_disturb_on", "Focus Mode"), tile("bedtime", "Night Light"));
        let grid = gtk::Grid::builder().column_spacing(8).row_spacing(8).column_homogeneous(true).build();
        for (i, t) in [&wifi, &bt, &focus, &night].iter().enumerate() { grid.attach(&t.root, i as i32 % 2, i as i32 / 2, 1, 1); }
        let (display, set_display) = slider("light_mode", "Display", |v| launch(&["brightnessctl", "-q", "-c", "backlight", "set", &format!("{v:.0}%")]));
        let (audio, set_audio) = slider("volume_up", "Audio", |v| launch(&["wpctl", "set-volume", "@DEFAULT_AUDIO_SINK@", &format!("{:.2}", v / 100.0)]));
        let segment = hbox!(4;);
        segment.set_homogeneous(true);
        let profiles: Vec<(&str, gtk::Button)> = [("performance", "Performance"), ("balanced", "Balanced"), ("power-saver", "Power Saver")].map(|(id, text)| {
            let b = button(text, &["mono"]);
            segment.append(&b);
            (id, b)
        }).into();
        let power = vbox!(4; label("POWER PROFILE", &["label", "muted"]), segment);
        // Only the outer computer can change the speed of its processor.
        if breteus_ui::run(&["systemd-detect-virt", "--vm"]).is_ok() {
            let note = wrapped("In a virtual machine the host computer decides the processor's speed. Set its power mode too.", &["body-sm", "muted"]);
            note.set_max_width_chars(48);
            power.append(&note);
        }
        let connect = hbox!(8;);
        connect.set_homogeneous(true);
        for (text, page) in [("Wi-Fi networks…", "network"), ("Bluetooth devices…", "bluetooth")] {
            let b = button(text, &[]);
            b.connect_clicked(move |b| { if let Some(w) = window_of(b) { w.set_visible(false); } launch(&["breteus-settings", "--page", page]); });
            connect.append(&b);
        }
        let settings = button("All settings", &[]);
        settings.connect_clicked(|b| { if let Some(w) = window_of(b) { w.set_visible(false); } launch(&["breteus-settings"]); });
        let panel = vbox!(16; hbox!(8; expand(label("Control Center", &["title"])), label("QUICK", &["mono", "accent-text"])), gtk::Separator::new(gtk::Orientation::Horizontal),
            grid, connect, display, audio, power, settings);
        panel.set_css_classes(&["panel", "auth", "reveal"]);
        panel.set_size_request(404, -1);
        let quick = overlay(app, "breteus-control-center", &panel, gtk::Align::End);

        let wifi = Rc::new(wifi);
        let bt = Rc::new(bt);
        let refresh: Rc<dyn Fn()> = Rc::new(glib::clone!(#[strong] wifi, #[strong] bt, #[strong] profiles, #[weak] display, #[weak] audio, move || {
            background(snapshot, glib::clone!(#[strong] wifi, #[strong] bt, #[strong] profiles, #[strong] set_display, #[strong] set_audio, move |s| {
                wifi.root.set_sensitive(s.wifi.is_some());
                let on = s.wifi.unwrap_or(false);
                wifi.set(on, if s.wifi.is_none() { "No adapter" } else if !on { "Disabled" } else if s.network.kind == "wifi" { &s.network.name } else { "Not connected" });
                bt.root.set_sensitive(s.bluetooth.is_some());
                bt.set(s.bluetooth.unwrap_or(false), if s.bluetooth.is_none() { "No adapter" } else { "" });
                display.set_visible(s.brightness.is_some());
                set_display(s.brightness.unwrap_or(0.0));
                audio.set_sensitive(s.volume.is_some());
                set_audio(s.volume.map_or(0.0, |v| v.0));
                for (id, b) in &profiles { b.set_css_classes(if s.profile == *id { &["mono", "suggested"] } else { &["mono"] }); }
            }));
        }));
        let act = |argv: Vec<String>, refresh: Rc<dyn Fn()>| background(move || breteus_ui::run(&argv.iter().map(String::as_str).collect::<Vec<_>>()), move |r| { if let Err(e) = r { alert(None, "That did not work", &e); } refresh(); });
        wifi.root.connect_clicked(glib::clone!(#[strong] refresh, #[weak(rename_to = state)] wifi.state, move |_| act(["nmcli", "radio", "wifi", if state.text() == "ON" { "off" } else { "on" }].map(String::from).into(), refresh.clone())));
        bt.root.connect_clicked(glib::clone!(#[strong] refresh, #[weak(rename_to = state)] bt.state, move |_| act(["bluetoothctl", "power", if state.text() == "ON" { "off" } else { "on" }].map(String::from).into(), refresh.clone())));
        for (id, b) in profiles.clone() { b.connect_clicked(glib::clone!(#[strong] refresh, move |_| { let refresh = refresh.clone(); daemon(breteus_ipc::Request::SetPowerProfile { profile: id.into() }, |_| {}, move |r| { if let Err(e) = r { alert(None, "The power profile was not changed", &e); } refresh(); }); })); }
        let save = |change: fn(&mut Config)| { if let Err(e) = Config::update(change) { alert(None, "Could not save the setting", &e.to_string()); } reload_config(); };
        focus.root.connect_clicked(move |_| save(|c| c.session.do_not_disturb ^= true));
        night.root.connect_clicked(move |_| save(|c| c.display.night_light ^= true));
        on_config(move |c| { focus.set(c.session.do_not_disturb, if c.session.do_not_disturb { "Alerts muted" } else { "Alerts shown" }); night.set(c.display.night_light, &format!("{} K", c.display.night_temperature)); });

        let calendar = gtk::Calendar::new();
        let list = vbox!(8;);
        let clear = button("Clear all", &["flat"]);
        clear.connect_clicked(glib::clone!(#[strong] notes, move |_| notes.clear()));
        let history = scrolled(&list);
        history.set_size_request(-1, 280);
        let panel = vbox!(16; calendar, gtk::Separator::new(gtk::Orientation::Horizontal), hbox!(8; expand(label("Notifications", &["title"])), clear), history);
        panel.set_css_classes(&["panel", "auth", "reveal"]);
        panel.set_size_request(404, -1);
        let day = overlay(app, "breteus-notifications", &panel, gtk::Align::End);

        let this = Rc::new(Self { quick, day, refresh, notes: notes.clone(), list, calendar });
        notes.on_change(glib::clone!(#[weak] this, move |_| if this.day.window.is_visible() { this.fill(); }));
        this
    }

    pub fn open_quick(&self) { (self.refresh)(); self.quick.window.present(); }
    pub fn open_day(self: &Rc<Self>) {
        if let Ok(now) = glib::DateTime::now_local() { self.calendar.set_date(&now); }
        self.fill();
        self.day.window.present();
    }
    fn fill(&self) {
        clear_box(&self.list);
        let cards = self.notes.list();
        if cards.is_empty() { self.list.append(&label("No notifications", &["muted"])); }
        for c in cards { self.list.append(&c); }
    }
}
