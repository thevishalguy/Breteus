//! Game Bar: records the screen, takes screenshots and shows performance, over whatever is running.
mod screen;
mod video;

use breteus_config::Config;
use breteus_ipc::sample::{Sampler, Snapshot};
use breteus_ui::{graph::*, gtk, gtk::{cairo, gdk, gio, glib, prelude::*}, *};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use std::{cell::{Cell, RefCell}, path::{Path, PathBuf}, rc::Rc, sync::{Arc, atomic::{AtomicBool, AtomicU32, Ordering}}, time::Duration};
use video::{News, Take};

const NAME: &str = "Game Bar";

fn main() -> glib::ExitCode {
    let app = application("org.breteus.GameBar", gio::ApplicationFlags::HANDLES_COMMAND_LINE);
    thread_local!(static BAR: RefCell<Option<Rc<Bar>>> = const { RefCell::new(None) });
    app.connect_command_line(|app, line| {
        let bar = BAR.with_borrow_mut(|b| b.get_or_insert_with(|| Bar::new(app)).clone());
        match line.arguments().get(1).and_then(|a| a.to_str()) {
            None => bar.toggle(),
            Some("--record") => bar.record(),
            Some("--screenshot") => bar.screenshot(),
            Some("--mute") => bar.mute(),
            Some(_) => { eprintln!("usage: breteus-gamebar [--record | --screenshot | --mute]"); return glib::ExitCode::from(2) }
        }
        glib::ExitCode::SUCCESS
    });
    app.run()
}

fn folder(kind: glib::UserDirectory, name: &str) -> PathBuf { glib::user_special_dir(kind).unwrap_or_else(|| glib::home_dir().join(name)) }
fn recordings() -> PathBuf { folder(glib::UserDirectory::Videos, "Videos").join("Captures") }
fn pictures() -> PathBuf { folder(glib::UserDirectory::Pictures, "Pictures") }
fn stamp(format: &str) -> String { glib::DateTime::now_local().and_then(|t| t.format(format)).map(String::from).unwrap_or_else(|_| "capture".into()) }
fn clock(s: u64) -> String { if s < 3600 { format!("{:02}:{:02}", s / 60, s % 60) } else { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } }

/// Shown by the desktop, which opens the file on a click even after this app has ended.
fn notify(title: &str, text: &str, opens: Option<&Path>) {
    let hints = glib::VariantDict::new(None);
    if let Some(p) = opens { hints.insert("x-breteus-open", p.to_string_lossy().as_ref()); }
    let note = glib::Variant::tuple_from_iter([NAME.to_variant(), 0u32.to_variant(), "".to_variant(), title.to_variant(), text.to_variant(), Vec::<String>::new().to_variant(), hints.end(), (-1i32).to_variant()]);
    let sent = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE).and_then(|b| b.call_sync(Some("org.freedesktop.Notifications"), "/org/freedesktop/Notifications", "org.freedesktop.Notifications", "Notify",
        Some(&note), None, gio::DBusCallFlags::NONE, 3000, gio::Cancellable::NONE));
    if let Err(e) = sent { eprintln!("{title}: {text} ({e})"); }
}

/// A window of the desktop's own layers, which no program can cover on `Overlay` and only full screen programs on `Top`.
fn layer(app: &gtk::Application, name: &str, layer: Layer, edges: &[Edge], child: &impl IsA<gtk::Widget>) -> gtk::Window {
    let w = gtk::Window::builder().application(app).css_classes(["clear"]).child(child).build();
    w.init_layer_shell();
    w.set_layer(layer);
    w.set_namespace(Some(name));
    for e in edges { w.set_anchor(*e, true); }
    w
}

/// Figures once a second, taken by a thread of its own, for as long as this lives.
struct Meter(Arc<AtomicBool>);
impl Drop for Meter { fn drop(&mut self) { self.0.store(true, Ordering::Relaxed); } }
impl Meter {
    fn start(screen: String, show: impl Fn(Snapshot, u32) + 'static) -> Self {
        let (stop, pictures) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicU32::new(0)));
        let (tx, rx) = async_channel::unbounded();
        let (ended, count) = (stop.clone(), pictures.clone());
        std::thread::spawn(move || {
            // One pixel of every picture the compositor puts on the screen is enough to count them.
            while !ended.load(Ordering::Relaxed) {
                let r = screen::Screen::open(&screen).and_then(|mut s| loop {
                    if ended.load(Ordering::Relaxed) { return Ok(()); }
                    if s.next(false, true, true, Duration::from_millis(500))?.is_some() { count.fetch_add(1, Ordering::Relaxed); }
                });
                if let Err(e) = r { eprintln!("frames are not counted: {e}"); std::thread::sleep(Duration::from_secs(2)); }
            }
        });
        let ended = stop.clone();
        std::thread::spawn(move || {
            let mut sampler = Sampler::new();
            while !ended.load(Ordering::Relaxed) {
                pictures.store(0, Ordering::Relaxed);
                std::thread::sleep(Duration::from_secs(1));
                if tx.send_blocking((sampler.totals(), pictures.load(Ordering::Relaxed))).is_err() { return; }
            }
        });
        glib::spawn_future_local(async move { while let Ok((s, n)) = rx.recv().await { show(s, n); } });
        Self(stop)
    }
}

struct Bar {
    app: gtk::Application, window: gtk::Window, time: gtk::Label, record: gtk::Button, options: gtk::Box, microphone: gtk::Button, keep: gtk::Switch,
    /// Small windows: the running recording, and the figures that stay on the screen.
    pill: gtk::Window, pill_time: gtk::Label, pill_mic: gtk::Button, figures: gtk::Window, line: gtk::Label,
    graphs: [Graph; 4], meter: RefCell<Option<Meter>>, take: RefCell<Option<Take>>,
    /// Captures on their way, during which the app must not end.
    busy: Cell<u32>,
}

/// A button with a picture and a text, which `set` can change.
fn labelled(name: &str, text: &str, class: &str) -> gtk::Button { let b = gtk::Button::builder().hexpand(true).css_classes([class]).build(); set(&b, name, text); b }
fn set(b: &gtk::Button, name: &str, text: &str) {
    let inside = hbox!(8; icon(name, 18), label(text, &[]));
    inside.set_halign(gtk::Align::Center);
    b.set_child(Some(&inside));
}
fn save(change: impl FnOnce(&mut Config)) { if let Err(e) = Config::update(change) { alert(None, "Could not save the setting", &e.to_string()); } reload_config(); }

impl Bar {
    fn new(app: &gtk::Application) -> Rc<Self> {
        let c = config().game_bar.clone();
        // ---- captures ----
        let shot = labelled("photo_camera", "Screenshot", "plain");
        let record = labelled("radio_button_checked", "Record", "suggested");
        let options = vbox!(4;);
        let switch = |title: &str, note: &str, on: bool, change: fn(&mut Config, bool)| {
            let s = gtk::Switch::builder().active(on).build();
            s.connect_active_notify(move |s| { let on = s.is_active(); save(|c| change(c, on)); });
            options.append(&row(title, note, &s));
        };
        switch("Sound", "What the computer plays", c.sound, |c, on| c.game_bar.sound = on);
        switch("Microphone", "Your voice, mixed in", c.microphone, |c, on| c.game_bar.microphone = on);
        switch("Pointer", "Show it in the video", c.pointer, |c, on| c.game_bar.pointer = on);
        switch("60 frames per second", "Smoother, but twice the work", c.frame_rate == 60, |c, on| c.game_bar.frame_rate = if on { 60 } else { 30 });
        let microphone = labelled("mic", "Mute microphone", "plain");
        microphone.set_visible(false);
        let open = |text: &str, path: fn() -> PathBuf| {
            let b = expand(button(text, &["plain"]));
            b.connect_clicked(move |b| {
                let p = path();
                let _ = std::fs::create_dir_all(&p);
                launch(&["breteus-files", &p.to_string_lossy()]);
                if let Some(w) = window_of(b) { w.close(); }
            });
            b
        };
        let buttons = hbox!(8; shot, record);
        buttons.set_homogeneous(true);
        let folders = hbox!(8; open("Screenshots", pictures), open("Recordings", recordings));
        folders.set_homogeneous(true);
        let keys = gtk::Grid::builder().column_spacing(16).row_spacing(4).build();
        for (i, (key, what)) in [("Super+Alt+Print", "Screenshot"), ("Super+Alt+R", "Start or stop recording"), ("Super+Alt+M", "Mute the microphone")].iter().enumerate() {
            keys.attach(&label(key, &["mono", "accent-text"]), 0, i as i32, 1, 1);
            keys.attach(&label(what, &["body-sm", "muted"]), 1, i as i32, 1, 1);
        }
        let capture = vbox!(12; label("CAPTURE", &["label", "muted"]), buttons, microphone, options, folders, keys);

        // ---- performance ----
        let graphs = [Graph::new("FRAMES PER SECOND (FPS)", 0.0, 56, |v| format!("{v:.0}")), Graph::new("CPU", 100.0, 56, as_percent), Graph::new("MEMORY", 100.0, 56, as_percent), Graph::new("GPU", 100.0, 56, as_percent)];
        // Few graphics drivers report their load.
        graphs[3].root.set_visible(false);
        let keep = gtk::Switch::new();
        let performance = vbox!(8; label("PERFORMANCE", &["label", "muted"]));
        for g in &graphs { performance.append(&g.root); }
        performance.append(&row("Keep on the screen", "One line of figures, over games too", &keep));

        for (p, width) in [(&capture, 380), (&performance, 340)] {
            for class in ["panel", "low", "auth"] { p.add_css_class(class); }
            p.set_size_request(width, -1);
            p.set_valign(gtk::Align::Start);
        }
        let time = label("", &["mono", "error-text"]);
        let close = icon_button("close", "Close (Esc)");
        close.add_css_class("flat");
        let head = hbox!(12; icon("sports_esports", 20), label(NAME, &["title"]), time, spacer(), label("ESC TO CLOSE", &["mono", "muted", "keycap"]), close);
        for class in ["panel", "low"] { head.add_css_class(class); }
        for c in std::iter::successors(head.first_child(), |c| c.next_sibling()) { c.set_margin_top(8); c.set_margin_bottom(8); }
        if let Some(c) = head.first_child() { c.set_margin_start(16); }
        if let Some(c) = head.last_child() { c.set_margin_end(8); }
        let all = vbox!(12; head, hbox!(12; capture, performance));
        all.set_halign(gtk::Align::Center);
        all.set_valign(gtk::Align::Start);
        all.set_margin_top(24);
        all.set_hexpand(true);
        let area = hbox!(0; all);
        area.add_css_class("scrim");
        let window = layer(app, "breteus-gamebar", Layer::Overlay, &[Edge::Top, Edge::Bottom, Edge::Left, Edge::Right], &area);
        window.set_exclusive_zone(-1);
        window.set_keyboard_mode(KeyboardMode::Exclusive);
        window.set_title(Some(NAME));

        // ---- small windows ----
        let pill_time = label("00:00", &["mono"]);
        let pill_mic = icon_button("mic", "Mute the microphone (Super+Alt+M)");
        let pill_stop = icon_button("stop", "Stop recording (Super+Alt+R)");
        let dot = icon("radio_button_checked", 14);
        dot.add_css_class("error-text");
        let pill_box = hbox!(8; dot, pill_time, pill_mic, pill_stop);
        for class in ["panel", "low", "statusbar"] { pill_box.add_css_class(class); }
        let pill = layer(app, "breteus-recording", Layer::Top, &[Edge::Top], &pill_box);
        pill.set_margin(Edge::Top, 8);
        let line = label("", &["mono"]);
        let line_box = hbox!(0; line);
        for class in ["panel", "low", "statusbar"] { line_box.add_css_class(class); }
        let figures = layer(app, "breteus-figures", Layer::Overlay, &[Edge::Top, Edge::Right], &line_box);
        for e in [Edge::Top, Edge::Right] { figures.set_margin(e, 8); }
        // The pointer belongs to the game below.
        figures.connect_map(|w| if let Some(s) = w.surface() { s.set_input_region(Some(&cairo::Region::create())); });

        let this = Rc::new(Self { app: app.clone(), window, time, record, options, microphone, keep, pill, pill_time, pill_mic, figures, line, graphs, meter: RefCell::default(), take: RefCell::default(), busy: Cell::default() });
        close.connect_clicked(glib::clone!(#[weak] this, move |_| this.hide()));
        shot.connect_clicked(glib::clone!(#[weak] this, move |_| this.screenshot()));
        this.record.connect_clicked(glib::clone!(#[weak] this, move |_| this.record()));
        pill_stop.connect_clicked(glib::clone!(#[weak] this, move |_| this.record()));
        for b in [&this.microphone, &this.pill_mic] { b.connect_clicked(glib::clone!(#[weak] this, move |_| this.mute())); }
        this.keep.connect_active_notify(glib::clone!(#[weak] this, move |s| { this.figures.set_visible(s.is_active()); this.measure(); }));
        this.window.connect_close_request(glib::clone!(#[weak] this, #[upgrade_or] glib::Propagation::Proceed, move |_| { this.hide(); glib::Propagation::Stop }));
        on_key(&this.window, glib::clone!(#[weak] this, #[upgrade_or] false, move |_, key, _| if key == gdk::Key::Escape { this.hide(); true } else { false }));
        let click = gtk::GestureClick::new();
        click.connect_pressed(glib::clone!(#[weak] this, #[weak] area, move |_, _, x, y| if area.pick(x, y, gtk::PickFlags::DEFAULT).as_ref() == Some(area.upcast_ref()) { this.hide(); }));
        area.add_controller(click);
        this
    }

    fn toggle(self: &Rc<Self>) {
        if self.window.is_visible() { return self.hide(); }
        self.window.present();
        self.measure();
    }
    fn hide(self: &Rc<Self>) { self.window.set_visible(false); self.measure(); self.settle(); }

    /// End the app once nothing of it is left on the screen.
    fn settle(&self) {
        if self.busy.get() == 0 && self.take.borrow().is_none() && !self.window.is_visible() && !self.figures.is_visible() { self.app.quit(); }
    }

    /// Take figures only while somebody sees them.
    fn measure(self: &Rc<Self>) {
        let wanted = self.window.is_visible() || self.figures.is_visible();
        if wanted == self.meter.borrow().is_some() { return; }
        self.meter.take();
        if !wanted { return; }
        self.here(|this, screen| {
            let show = glib::clone!(#[weak] this, move |s: Snapshot, pictures: u32| this.show(&s, pictures));
            this.meter.replace(Some(Meter::start(screen, show)));
        });
    }

    fn show(&self, s: &Snapshot, pictures: u32) {
        let memory = if s.mem_total == 0 { 0.0 } else { s.mem_used as f64 * 100.0 / s.mem_total as f64 };
        let [frames, cpu, mem, gpu] = &self.graphs;
        frames.push(pictures as f64, &pictures.to_string());
        cpu.push(s.cpu, &as_percent(s.cpu));
        mem.push(memory, &format!("{} / {}", bytes(s.mem_used), bytes(s.mem_total)));
        let mut line = format!("{pictures:>3} FPS  CPU {:>3.0}%  RAM {}", s.cpu, bytes(s.mem_used));
        if let Some(g) = &s.gpu {
            gpu.root.set_visible(true);
            gpu.push(g.busy, &as_percent(g.busy));
            line += &format!("  GPU {:>3.0}%", g.busy);
        }
        self.line.set_text(&line);
    }

    /// Call with the name of the screen in use: the only one, or the one where the compositor puts a new window.
    fn here(self: &Rc<Self>, then: impl FnOnce(&Rc<Self>, String) + 'static) {
        let all = monitors();
        let name = |m: &gdk::Monitor| m.connector().map(String::from).unwrap_or_default();
        if let [one] = &all[..] { return then(self, name(one)); }
        let open = self.window.is_visible();
        let probe = if open { self.window.clone() } else { layer(&self.app, "breteus-probe", Layer::Overlay, &[Edge::Top], &gtk::Box::builder().width_request(1).height_request(1).build()) };
        if !open { probe.present(); }
        glib::timeout_add_local_once(Duration::from_millis(200), glib::clone!(#[strong(rename_to = this)] self, move || {
            let found = probe.surface().and_then(|s| gtk::prelude::RootExt::display(&probe).monitor_at_surface(&s)).or(all.into_iter().next());
            if !open { probe.destroy(); }
            if let Some(m) = found { then(&this, name(&m)); }
        }));
    }

    /// Hide the bar, and go on when it is gone from the screen.
    fn away(self: &Rc<Self>, then: impl FnOnce(&Rc<Self>, String) + 'static) {
        let open = self.window.is_visible();
        self.busy.set(self.busy.get() + 1);
        self.here(move |this, screen| {
            if open { this.hide(); }
            glib::timeout_add_local_once(Duration::from_millis(if open { 350 } else { 0 }), glib::clone!(#[strong] this, move || {
                then(&this, screen);
                this.busy.set(this.busy.get() - 1);
                this.settle();
            }));
        });
    }

    fn screenshot(self: &Rc<Self>) {
        self.away(|this, screen| {
            this.busy.set(this.busy.get() + 1);
            let to = pictures().join(stamp("screenshot-%Y%m%d-%H%M%S.png"));
            let file = to.clone();
            background(move || shoot(&screen, &file), glib::clone!(#[strong] this, move |r: Result<(), String>| {
                match r { Ok(()) => notify("Screenshot saved", "Also on the clipboard. Select to open it.", Some(&to)), Err(e) => notify("No screenshot was taken", &e, None) }
                this.busy.set(this.busy.get() - 1);
                this.settle();
            }));
        });
    }

    fn mute(&self) {
        if let Some(t) = self.take.borrow().as_ref().filter(|t| t.microphone) {
            let muted = t.mute();
            let name = if muted { "mic_off" } else { "mic" };
            set(&self.microphone, name, if muted { "Unmute microphone" } else { "Mute microphone" });
            self.pill_mic.set_icon_name(&icon_name(name));
        }
        self.settle();
    }

    /// Start, or stop when one is running.
    fn record(self: &Rc<Self>) {
        if let Some(t) = self.take.borrow().as_ref() { return t.stop(); }
        self.away(|this, screen| {
            // A second press while the first one was still on its way.
            if this.take.borrow().is_some() { return; }
            let c = config().game_bar.clone();
            let there = |device: &str| run(&["wpctl", "inspect", device]).is_ok();
            let microphone = c.microphone && there("@DEFAULT_AUDIO_SOURCE@");
            if c.microphone && !microphone { notify("No microphone found", "The recording has no voice.", None); }
            let to = recordings().join(stamp("Recording %Y-%m-%d %H-%M-%S.mp4"));
            if let Err(e) = std::fs::create_dir_all(recordings()) { return notify("Nothing is recorded", &e.to_string(), None); }
            let (take, news) = video::record(video::Settings { screen, sound: c.sound && there("@DEFAULT_AUDIO_SINK@"), microphone, pointer: c.pointer, frame_rate: c.frame_rate, to: to.clone() });
            this.take.replace(Some(take));
            this.state(Some(microphone));
            glib::spawn_future_local(glib::clone!(#[strong] this, async move {
                while let Ok(n) = news.recv().await {
                    match n {
                        News::Seconds(s) => for l in [&this.time, &this.pill_time] { l.set_text(&clock(s)); },
                        News::Finished(r) => {
                            let kept = to.exists();
                            match r {
                                Ok(()) => notify("Recording saved", &format!("{}. Select to play it.", bytes(to.metadata().map_or(0, |m| m.len()))), Some(&to)),
                                Err(e) => notify(if kept { "The recording ended" } else { "Nothing is recorded" }, &e, kept.then_some(&to)),
                            }
                            this.take.take();
                            this.state(None);
                            this.settle();
                        }
                    }
                }
            }));
        });
    }

    /// Show whether a recording runs, and with a microphone.
    fn state(&self, running: Option<bool>) {
        let on = running.is_some();
        set(&self.record, if on { "stop" } else { "radio_button_checked" }, if on { "Stop recording" } else { "Record" });
        set(&self.microphone, "mic", "Mute microphone");
        self.pill_mic.set_icon_name(&icon_name("mic"));
        for w in [&self.microphone, &self.pill_mic] { w.set_visible(running == Some(true)); }
        self.options.set_sensitive(!on);
        self.time.set_text(if on { "Starting" } else { "" });
        self.pill_time.set_text("Starting");
        self.pill.set_visible(on);
    }
}

/// One picture into a PNG file and onto the clipboard.
fn shoot(screen: &str, to: &Path) -> Result<(), String> {
    let mut screen = screen::Screen::open(screen)?;
    let picture = screen.next(false, false, false, Duration::from_secs(5))?.ok_or("The screen gave no picture.")?;
    use gdk::MemoryFormat as M;
    let format = match video::layout(picture.format) { Some("BGRx") => M::B8g8r8x8, Some("BGRA") => M::B8g8r8a8Premultiplied, Some("RGBx") => M::R8g8b8x8, Some("RGBA") => M::R8g8b8a8Premultiplied, Some("RGB") => M::R8g8b8, Some("BGR") => M::B8g8r8,
        _ => return Err(format!("The screen has colours of an unknown kind: {:?}", picture.format)) };
    let (width, height) = (picture.width, picture.height);
    let data = picture.packed(width, height);
    let stride = data.len() / height.max(1);
    std::fs::create_dir_all(to.parent().unwrap_or(Path::new("/"))).map_err(|e| e.to_string())?;
    gdk::MemoryTexture::new(width as i32, height as i32, format, &glib::Bytes::from_owned(data), stride).save_to_png(to).map_err(|e| e.to_string())?;
    // It stays behind to serve the clipboard after this app has ended.
    let file = std::fs::File::open(to).map_err(|e| e.to_string())?;
    if let Err(e) = std::process::Command::new("wl-copy").args(["-t", "image/png"]).stdin(file).status() { eprintln!("not on the clipboard: {e}"); }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn long_recordings() { assert_eq!((super::clock(65), super::clock(3725)), ("01:05".into(), "1:02:05".into())); }
}
