//! GTK pieces shared by the shell and every app: live theme, small widget builders, dialogs, background work.
pub mod encoding;
pub mod graph;
pub use async_channel;
pub use gtk;
use breteus_config::Config;
pub use breteus_config::write_atomic as write_file;
use gtk::{gdk, gio, glib, prelude::*};
use std::{cell::{Cell, RefCell}, process::Command, rc::Rc, time::Duration};

/// Box of widgets: `hbox!(8; a, b)`.
#[macro_export]
macro_rules! hbox { ($s:expr; $($w:expr),* $(,)?) => {{
    let b = $crate::gtk::Box::new($crate::gtk::Orientation::Horizontal, $s);
    $( $crate::gtk::prelude::BoxExt::append(&b, &$w); )* b
}}; }
#[macro_export]
macro_rules! vbox { ($s:expr; $($w:expr),* $(,)?) => {{
    let b = $crate::gtk::Box::new($crate::gtk::Orientation::Vertical, $s);
    $( $crate::gtk::prelude::BoxExt::append(&b, &$w); )* b
}}; }

type Listener = Rc<dyn Fn(&Config)>;
struct Theme { config: Rc<Config>, css: gtk::CssProvider, listeners: Vec<Listener>, _monitor: gio::FileMonitor }
thread_local!(static THEME: RefCell<Option<Theme>> = const { RefCell::new(None) });

pub fn config() -> Rc<Config> {
    THEME.with_borrow(|t| t.as_ref().map(|t| t.config.clone())).unwrap_or_else(|| Rc::new(Config::load()))
}

/// Called now and again whenever the theme file changes.
pub fn on_config(listener: impl Fn(&Config) + 'static) {
    let listener: Listener = Rc::new(listener);
    listener(&config());
    THEME.with_borrow_mut(|t| if let Some(t) = t { t.listeners.push(listener) });
}

pub fn reload_config() {
    let new = Rc::new(Config::load());
    let listeners = THEME.with_borrow_mut(|t| {
        let t = t.as_mut()?;
        if t.config == new { return None; }
        t.config = new.clone();
        t.css.load_from_string(&css(&new));
        Some(t.listeners.clone())
    });
    for l in listeners.into_iter().flatten() { l(&new); }
}

/// True in virtual machines, safe mode and without a graphics chip: the processor draws every pixel.
pub fn drawn_by_processor() -> bool { std::env::var_os("GSK_RENDERER").is_some_and(|r| r == "cairo") }

/// The style sheet, without motion where each frame of it would hold up the processor.
fn css(config: &Config) -> String {
    let mut config = config.clone();
    config.appearance.animations &= !drawn_by_processor();
    if let Some(s) = gtk::Settings::default() { s.set_gtk_enable_animations(config.appearance.animations); }
    breteus_theme::gtk_css(&config)
}

/// Load the theme and follow changes to it. Call once GTK is initialised.
pub fn init_theme() {
    if THEME.with_borrow(|t| t.is_some()) { return; }
    let display = gdk::Display::default().expect("no display");
    if let Some(settings) = gtk::Settings::default() {
        settings.set_gtk_interface_color_scheme(gtk::InterfaceColorScheme::Dark);
        settings.set_gtk_font_name(Some("Work Sans 10.5"));
        settings.set_gtk_icon_theme_name(Some("Adwaita"));
    }
    let icons = gtk::IconTheme::for_display(&display);
    if let Some(dir) = std::env::var_os("BRETEUS_ICONS") { icons.add_search_path(dir); }

    let config = Rc::new(Config::load());
    let css = gtk::CssProvider::new();
    css.connect_parsing_error(|_, section, error| eprintln!("theme css: {error} at {}", section.to_str()));
    css.load_from_string(&self::css(&config));
    gtk::style_context_add_provider_for_display(&display, &css, gtk::STYLE_PROVIDER_PRIORITY_USER);

    let dir = Config::user_file().parent().expect("theme file has a parent").to_path_buf();
    let _ = std::fs::create_dir_all(&dir);
    let monitor = gio::File::for_path(&dir).monitor_directory(gio::FileMonitorFlags::WATCH_MOVES, gio::Cancellable::NONE)
        .expect("cannot watch the settings folder");
    let pending = Rc::new(RefCell::new(None::<glib::SourceId>));
    monitor.connect_changed(move |_, _, _, _| {
        // Editors and atomic saves emit bursts of events.
        if let Some(id) = pending.take() { id.remove(); }
        let slot = pending.clone();
        pending.replace(Some(glib::timeout_add_local_once(Duration::from_millis(60), move || { slot.take(); reload_config(); })));
    });
    THEME.set(Some(Theme { config, css, listeners: Vec::new(), _monitor: monitor }));
}

/// A themed `GtkApplication`.
pub fn application(id: &str, flags: gio::ApplicationFlags) -> gtk::Application {
    // Dialogs opened without the application take their Wayland app id from this name.
    glib::set_prgname(Some(id));
    let app = gtk::Application::new(Some(id), flags);
    app.connect_startup(|_| init_theme());
    app
}

/// `Ctrl+Q` quits the whole application; closing a window only closes that window.
pub fn quit_shortcut(app: &gtk::Application) {
    let action = gio::ActionEntry::builder("quit").activate(|app: &gtk::Application, _, _| {
        for w in app.windows() { w.close(); }
    }).build();
    app.add_action_entries([action]);
    app.set_accels_for_action("app.quit", &["<Ctrl>q"]);
}

pub fn label(text: &str, classes: &[&str]) -> gtk::Label {
    gtk::Label::builder().label(text).xalign(0.0).css_classes(classes.to_vec()).build()
}
pub fn wrapped(text: &str, classes: &[&str]) -> gtk::Label {
    let l = label(text, classes);
    l.set_wrap(true);
    l.set_wrap_mode(gtk::pango::WrapMode::WordChar);
    l
}
pub fn ellipsized(text: &str, classes: &[&str]) -> gtk::Label {
    let l = label(text, classes);
    l.set_ellipsize(gtk::pango::EllipsizeMode::End);
    l
}
/// Material symbol by its plain name.
pub fn icon(name: &str, size: i32) -> gtk::Image {
    gtk::Image::builder().icon_name(icon_name(name)).pixel_size(size).build()
}
pub fn icon_name(name: &str) -> String { format!("breteus-{name}-symbolic") }

pub fn icon_button(name: &str, tooltip: &str) -> gtk::Button {
    let b = gtk::Button::builder().child(&icon(name, 16)).tooltip_text(tooltip).css_classes(["icon"]).valign(gtk::Align::Center).build();
    b.update_property(&[gtk::accessible::Property::Label(tooltip)]);
    b
}
pub fn button(text: &str, classes: &[&str]) -> gtk::Button {
    gtk::Button::builder().label(text).css_classes(classes.to_vec()).valign(gtk::Align::Center).build()
}
pub fn expand<W: IsA<gtk::Widget>>(w: W) -> W { w.set_hexpand(true); w }
pub fn spacer() -> gtk::Box { expand(gtk::Box::new(gtk::Orientation::Horizontal, 0)) }

/// Settings-style row: title, description, control on the right.
pub fn row(title: &str, subtitle: &str, control: &impl IsA<gtk::Widget>) -> gtk::Box {
    let text = vbox!(4; label(title, &[]));
    if !subtitle.is_empty() { text.append(&wrapped(subtitle, &["body-sm", "muted"])); }
    text.set_hexpand(true);
    text.set_valign(gtk::Align::Center);
    control.set_valign(gtk::Align::Center);
    control.as_ref().update_property(&[gtk::accessible::Property::Label(title)]);
    let row = hbox!(16; text);
    row.append(control);
    row.add_css_class("card");
    row
}

pub fn clear(container: &impl IsA<gtk::Widget>) {
    while let Some(child) = container.as_ref().first_child() { child.unparent(); }
}
pub fn clear_box(container: &gtk::Box) { while let Some(c) = container.first_child() { container.remove(&c); } }

pub fn scrolled(child: &impl IsA<gtk::Widget>) -> gtk::ScrolledWindow {
    gtk::ScrolledWindow::builder().child(child).hscrollbar_policy(gtk::PolicyType::Never).hexpand(true).vexpand(true).build()
}

/// Run blocking work on a thread and handle its result on the main loop.
pub fn background<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static, done: impl FnOnce(T) + 'static) {
    glib::spawn_future_local(async move {
        match gio::spawn_blocking(work).await { Ok(v) => done(v), Err(_) => eprintln!("background task panicked") }
    });
}

/// Run one of Wine's tools and return all it printed. Wine's services stay for a while after the first program and would hold a pipe open, so the output goes through a file.
pub fn run_wine(argv: &[&str]) -> Result<String, String> {
    let err = |e: std::io::Error| format!("{}: {e}", argv[0]);
    let path = glib::user_cache_dir().join(format!("breteus/wine-{}.log", std::process::id()));
    std::fs::create_dir_all(path.parent().expect("has parent")).map_err(err)?;
    let file = std::fs::File::create(&path).map_err(err)?;
    let status = Command::new(argv[0]).args(&argv[1..]).stdin(std::process::Stdio::null()).stdout(file.try_clone().map_err(err)?).stderr(file).status();
    let text = String::from_utf8_lossy(&std::fs::read(&path).unwrap_or_default()).into_owned();
    let _ = std::fs::remove_file(&path);
    let status = status.map_err(err)?;
    if status.success() { Ok(text) } else { Err(text.lines().rfind(|l| !l.trim().is_empty()).map_or(format!("{} failed ({status})", argv[0]), String::from)) }
}

/// Name, maker and version that a Windows program carries in its resources, which 7-Zip writes out as a text file.
pub fn windows_facts(path: &std::path::Path) -> Vec<(String, String)> {
    let out = Command::new("timeout").args(["30", "7z", "e", "-tPE", "-so", "-y", "-r", "--"]).arg(path).arg("version.txt").output();
    let text = out.ok().and_then(|o| encoding::decode(&o.stdout)).map(|t| t.0).unwrap_or_default();
    [("FileDescription", "Description"), ("ProductName", "Product"), ("CompanyName", "Company"), ("FileVersion", "Version"), ("LegalCopyright", "Copyright")].into_iter().filter_map(|(key, title)| {
        let value = text.lines().find(|l| l.contains(&format!("\"{key}\"")))?.split('"').nth(3)?.trim_end_matches("\\0").trim();
        (!value.is_empty()).then(|| (title.into(), value.into()))
    }).collect()
}

/// Capture a command's stdout, or its stderr as the error.
pub fn run(argv: &[&str]) -> Result<String, String> {
    let out = Command::new(argv[0]).args(&argv[1..]).env("LC_ALL", "C.UTF-8").output().map_err(|e| format!("{}: {e}", argv[0]))?;
    if out.status.success() { return Ok(String::from_utf8_lossy(&out.stdout).into_owned()); }
    let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
    Err(if err.is_empty() { format!("{} failed ({})", argv[0], out.status) } else { err })
}

/// Start a program and reap it when it ends.
pub fn launch(argv: &[&str]) {
    let argv: Vec<&std::ffi::OsStr> = argv.iter().map(std::ffi::OsStr::new).collect();
    match gio::Subprocess::newv(&argv, gio::SubprocessFlags::NONE) {
        Ok(p) => p.wait_async(gio::Cancellable::NONE, |_| {}),
        Err(e) => eprintln!("cannot start {:?}: {e}", argv[0]),
    }
}

/// Send a request to the root daemon without blocking the UI.
pub fn daemon(request: breteus_ipc::Request, progress: impl Fn(String) + 'static, done: impl FnOnce(Result<Option<bool>, String>) + 'static) {
    with_progress(move |line| breteus_ipc::call(&request, line), progress, done);
}

/// Run a long command without blocking the UI, reporting each line it prints. The last line is the error if it fails.
pub fn run_live(argv: &[&str], progress: impl Fn(String) + 'static, done: impl FnOnce(Result<(), String>) + 'static) {
    let argv: Vec<String> = argv.iter().map(|a| a.to_string()).collect();
    with_progress(move |report| {
        let mut child = Command::new("/bin/sh").args(["-c", "exec 2>&1; exec \"$@\"", "sh"]).args(&argv).env("LC_ALL", "C.UTF-8")
            .stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).spawn().map_err(|e| format!("{}: {e}", argv[0]))?;
        let mut last = String::new();
        for line in std::io::BufRead::lines(std::io::BufReader::new(child.stdout.take().expect("piped"))).map_while(Result::ok) {
            if line.trim().is_empty() { continue; }
            last = line.trim().to_string();
            report(last.clone());
        }
        if child.wait().map_err(|e| e.to_string())?.success() { Ok(()) } else { Err(last) }
    }, progress, done);
}

fn with_progress<T: Send + 'static>(work: impl FnOnce(&mut dyn FnMut(String)) -> Result<T, String> + Send + 'static, progress: impl Fn(String) + 'static, done: impl FnOnce(Result<T, String>) + 'static) {
    let (tx, rx) = async_channel::unbounded();
    let result = gio::spawn_blocking(move || work(&mut |line| { let _ = tx.send_blocking(line); }));
    glib::spawn_future_local(async move {
        while let Ok(line) = rx.recv().await { progress(line); }
        done(result.await.unwrap_or_else(|_| Err("request crashed".into())));
    });
}

/// The one modal dialog used across the system. `buttons` are (label, css class); the last is the default.
/// `done` gets the pressed index, or `None` when dismissed.
pub fn dialog(parent: Option<&gtk::Window>, title: &str, heading: &str, body: &str, extra: Option<&gtk::Widget>,
    buttons: &[(&str, &str)], done: impl Fn(Option<usize>) + 'static) -> gtk::Window {
    let win = gtk::Window::builder().title(title).decorated(false).resizable(false).modal(true)
        .css_classes(["panel", "prompt"]).build();
    win.set_transient_for(parent);
    if parent.is_none() && let Some(app) = gio::Application::default().and_downcast::<gtk::Application>() { win.set_application(Some(&app)); }
    let done = Rc::new(done);
    let answered = Rc::new(Cell::new(false));

    let close = gtk::Button::builder().css_classes(["dot"]).valign(gtk::Align::Center).tooltip_text("Close").build();
    close.update_property(&[gtk::accessible::Property::Label("Close")]);
    close.connect_clicked(glib::clone!(#[weak] win, move |_| win.close()));
    let header = hbox!(8; close, expand(label(title, &["label"])), icon("verified_user", 16));
    header.add_css_class("toolbar");
    let handle = gtk::WindowHandle::builder().child(&header).build();

    // Without a limit a wrapped label asks for the width of its whole text.
    let limited = |text: &str, classes: &[&str], chars: i32| { let l = wrapped(text, classes); l.set_max_width_chars(chars); l };
    let content = vbox!(8; limited(heading, &["title"], 40));
    content.set_size_request(368, -1);
    if !body.is_empty() {
        let text = limited(body, &["body-sm", "muted"], 52);
        text.set_selectable(true);
        text.set_can_focus(false);
        content.append(&text);
    }
    if let Some(w) = extra { content.append(w); }
    let actions = hbox!(8;);
    actions.set_halign(gtk::Align::End);
    actions.set_margin_top(8);
    for (i, (text, class)) in buttons.iter().enumerate() {
        let b = button(text, &[class]);
        b.connect_clicked(glib::clone!(#[weak] win, #[strong] done, #[strong] answered, move |_| {
            answered.set(true);
            done(Some(i));
            win.close();
        }));
        actions.append(&b);
        if i + 1 == buttons.len() { win.set_default_widget(Some(&b)); }
    }
    content.append(&actions);
    for m in [gtk::Widget::set_margin_top, gtk::Widget::set_margin_bottom, gtk::Widget::set_margin_start, gtk::Widget::set_margin_end] { m(content.upcast_ref(), 16); }
    win.set_child(Some(&vbox!(0; handle, content)));
    win.connect_close_request(move |_| { if !answered.replace(true) { done(None); } glib::Propagation::Proceed });
    on_key(&win, |w, key, _| if key == gdk::Key::Escape { w.close(); true } else { false });
    win.present();
    // Start in the first field; a dialog without fields starts on the default button, so Enter does what is highlighted.
    if !extra.is_some_and(|w| w.child_focus(gtk::DirectionType::TabForward)) && let Some(b) = win.default_widget() { b.grab_focus(); }
    win
}

pub fn alert(parent: Option<&gtk::Window>, heading: &str, body: &str) {
    dialog(parent, "Breteus", heading, body, None, &[("OK", "suggested")], |_| {});
}

/// Ask before something destructive; `yes` runs only on an explicit click.
pub fn confirm(parent: Option<&gtk::Window>, heading: &str, body: &str, action: &str, yes: impl Fn() + 'static) {
    dialog(parent, "Confirm", heading, body, None, &[(action, "destructive"), ("Cancel", "suggested")], move |i| if i == Some(0) { yes() });
}

/// Ask for a line of text.
pub fn prompt(parent: Option<&gtk::Window>, heading: &str, initial: &str, action: &str, done: impl Fn(String) + 'static) {
    let entry = gtk::Entry::builder().text(initial).activates_default(true).build();
    let read = entry.clone();
    dialog(parent, "Breteus", heading, "", Some(entry.upcast_ref()), &[("Cancel", ""), (action, "suggested")], move |i| {
        let text = read.text();
        if i == Some(1) && !text.is_empty() { done(text.into()); }
    });
    entry.grab_focus();
}

pub fn window_of(w: &impl IsA<gtk::Widget>) -> Option<gtk::Window> { w.as_ref().root().and_downcast() }

pub fn on_key<W: IsA<gtk::Widget>>(widget: &W, handler: impl Fn(&W, gdk::Key, gdk::ModifierType) -> bool + 'static) {
    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    let weak = widget.downgrade();
    keys.connect_key_pressed(move |_, key, _, mods| match weak.upgrade() {
        Some(w) if handler(&w, key, mods) => glib::Propagation::Stop,
        _ => glib::Propagation::Proceed,
    });
    widget.add_controller(keys);
}

thread_local!(static HOLD: Cell<bool> = const { Cell::new(false) });
/// Stop the video wallpaper, for as long as a window covers it.
pub fn hold_video(hold: bool) { HOLD.set(hold); }

/// Frames a second; half as many where the processor draws them.
pub fn video_rate() -> u32 { if drawn_by_processor() { 15 } else { 30 } }

/// Repeat a video in a picture, `size` large. GStreamer runs as a process of its own and hands over finished frames of exactly that size:
/// GTK's own player loads a graphics driver (200 MB) and converts the colours of each frame so slowly that one core is busy with it.
fn play(path: &str, picture: &gtk::Picture, size: (i32, i32)) {
    use std::io::Read;
    let ((w, h), rate) = (size, video_rate());
    let frame = w as usize * h as usize * 4;
    let argv = ["-q", "filesrc", &format!("location={path}"), "!", "matroskademux", "!", "vp8dec", "!", "videorate", "!", &format!("video/x-raw,framerate={rate}/1"), "!", "aspectratiocrop", &format!("aspect-ratio={w}/{h}"), "!",
        "videoconvertscale", "!", &format!("video/x-raw,format=BGRA,width={w},height={h},pixel-aspect-ratio=1/1"), "!", "fdsink", "fd=1"].map(String::from);
    // Opaque pixels, but in the one format that GTK draws without converting them, which takes a third of the time.
    // One frame waits here and the next in the pipe; then GStreamer stands still. So not taking frames is all it needs to pause.
    let (tx, rx) = async_channel::bounded(1);
    std::thread::spawn(move || loop {
        let mut child = match Command::new("gst-launch-1.0").args(&argv).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).spawn() { Ok(c) => c, Err(e) => return eprintln!("video wallpaper: {e}") };
        let mut out = child.stdout.take().expect("piped");
        let mut frames = 0;
        let open = loop {
            let mut data = vec![0; frame];
            if out.read_exact(&mut data).is_err() { break true; }
            frames += 1;
            if tx.send_blocking(data).is_err() { break false; }
        };
        drop(out);
        let _ = child.kill();
        let _ = child.wait();
        if !open { return; }
        if frames == 0 { return eprintln!("video wallpaper: no picture in the video"); }
    });
    // The compositor asks for no frames of what is hidden, such as everything behind the lock screen; then nothing is painted.
    let unpainted = Rc::new(Cell::new(None::<std::time::Instant>));
    picture.connect_realize(glib::clone!(#[strong] unpainted, move |p| if let Some(clock) = p.frame_clock() { let unpainted = unpainted.clone(); clock.connect_after_paint(move |_| unpainted.set(None)); }));
    glib::timeout_add_local(Duration::from_millis(1000 / u64::from(rate)), glib::clone!(#[weak] picture, #[upgrade_or] glib::ControlFlow::Break, move || {
        if HOLD.get() || unpainted.get().is_some_and(|t| t.elapsed() > Duration::from_secs(1)) { return glib::ControlFlow::Continue; }
        match rx.try_recv() {
            Ok(data) => {
                if unpainted.get().is_none() { unpainted.set(Some(std::time::Instant::now())); }
                picture.set_paintable(Some(&gdk::MemoryTexture::new(w, h, gdk::MemoryFormat::B8g8r8a8Premultiplied, &glib::Bytes::from_owned(data), w as usize * 4)));
            }
            Err(async_channel::TryRecvError::Closed) => return glib::ControlFlow::Break,
            Err(async_channel::TryRecvError::Empty) => {}
        }
        glib::ControlFlow::Continue
    }));
}

/// How large to make the frames: the monitor's shape if the video fills it, otherwise the video's own size, and no more than full HD.
fn video_size(monitor: Option<(i32, i32)>, fill: bool, still: &std::path::Path) -> (i32, i32) {
    let (w, h) = monitor.filter(|_| fill).or_else(|| gtk::gdk_pixbuf::Pixbuf::file_info(still).map(|i| (i.1, i.2))).unwrap_or((1280, 720));
    let factor = (1920.0 / f64::from(w.max(1))).min(1200.0 / f64::from(h.max(1))).min(1.0);
    ((f64::from(w) * factor).round().max(1.0) as i32, (f64::from(h) * factor).round().max(1.0) as i32)
}

/// Wallpaper of one monitor under its dark scrim. Follows the theme.
pub fn wallpaper(monitor: Option<&gdk::Monitor>, scrim: Option<f64>) -> gtk::Overlay {
    use breteus_config::Fit;
    let holder = gtk::Overlay::new();
    // One layer for good: callers put their own widgets on top of it.
    let shade = gtk::Picture::builder().content_fit(gtk::ContentFit::Fill).can_shrink(true).build();
    let darken = |shade: &gtk::Picture, alpha: f64| {
        let one = gtk::Snapshot::new();
        one.append_color(&gdk::RGBA::new(0.0196, 0.0196, 0.0196, alpha as f32), &gtk::graphene::Rect::new(0.0, 0.0, 1.0, 1.0));
        shade.set_paintable(one.to_paintable(Some(&gtk::graphene::Size::new(1.0, 1.0))).as_ref());
    };
    darken(&shade, scrim.unwrap_or(0.0));
    holder.add_overlay(&shade);
    let geometry = monitor.map(|m| m.geometry());
    let monitor_size = monitor.map(|m| (m.geometry().width(), m.geometry().height(), m.scale()));
    let weak = holder.downgrade();
    let last = RefCell::new(None);
    on_config(move |c| {
        let Some(holder) = weak.upgrade() else { return };
        let a = &c.appearance;
        if scrim.is_none() { darken(&shade, a.scrim); }
        let key = (a.wallpaper.clone(), a.wallpaper_fit);
        if last.borrow().as_ref() == Some(&key) { return; }
        let picture = gtk::Picture::builder().can_shrink(true).build();
        let still = breteus_config::still(&a.wallpaper);
        // Only the desktop moves; the login and lock screens show one frame.
        if breteus_config::is_video(&a.wallpaper) && scrim.is_none() {
            let whole = monitor_size.map(|(w, h, scale)| ((f64::from(w) * scale).round() as i32, (f64::from(h) * scale).round() as i32));
            play(&a.wallpaper, &picture, video_size(whole, a.wallpaper_fit == Fit::Fill, &still));
        }
        else { match gdk::Texture::from_filename(&still) { Ok(t) => picture.set_paintable(Some(&t)), Err(e) => eprintln!("wallpaper {}: {e}", still.display()) } }
        picture.set_content_fit(match a.wallpaper_fit {
            Fit::Fill | Fit::Span => gtk::ContentFit::Cover, Fit::Fit => gtk::ContentFit::Contain, Fit::Center => gtk::ContentFit::ScaleDown,
        });
        let child: gtk::Widget = match (a.wallpaper_fit, geometry) {
            (Fit::Span, Some(g)) => {
                // One picture over the whole desktop, of which this monitor shows its own part.
                let all = monitors().iter().fold(g, |all, m| all.union(&m.geometry()));
                picture.set_size_request(all.width(), all.height());
                let fixed = gtk::Fixed::builder().overflow(gtk::Overflow::Hidden).build();
                fixed.put(&picture, (all.x() - g.x()) as f64, (all.y() - g.y()) as f64);
                gtk::ScrolledWindow::builder().child(&fixed).hscrollbar_policy(gtk::PolicyType::External).vscrollbar_policy(gtk::PolicyType::External).build().upcast()
            }
            _ => picture.upcast(),
        };
        holder.set_child(Some(&child));
        last.replace(Some(key));
    });
    holder
}

pub fn monitors() -> Vec<gdk::Monitor> {
    let list = gdk::Display::default().expect("no display").monitors();
    (0..list.n_items()).filter_map(|i| list.item(i).and_downcast()).collect()
}

pub fn user_name() -> String { glib::user_name().to_string_lossy().into_owned() }
/// Two-letter avatar text.
pub fn initials(name: &str) -> String {
    let words: Vec<&str> = name.split([' ', '-', '_', '.']).filter(|w| !w.is_empty()).collect();
    let text: String = if words.len() > 1 { words.iter().take(2).filter_map(|w| w.chars().next()).collect() } else { name.chars().take(2).collect() };
    text.to_uppercase()
}
pub fn avatar(name: &str, small: bool) -> gtk::Label {
    let l = label(&initials(name), if small { &["avatar", "small"] } else { &["avatar"] });
    l.set_xalign(0.5);
    l.set_valign(gtk::Align::Center);
    l
}

pub fn bytes(n: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let (mut v, mut u) = (n as f64, 0);
    while v >= 1024.0 && u < 4 { v /= 1024.0; u += 1; }
    if u == 0 { format!("{n} B") } else { format!("{v:.1} {}", UNITS[u]) }
}

#[cfg(test)]
mod tests {
    #[test]
    fn video_frames_fit_the_screen() {
        let none = std::path::Path::new("/none");
        assert_eq!(super::video_size(Some((1280, 800)), true, none), (1280, 800));
        assert_eq!(super::video_size(Some((3840, 2160)), true, none), (1920, 1080));
        assert_eq!(super::video_size(None, true, none), (1280, 720));
    }

    #[test]
    fn formats() {
        assert_eq!(super::bytes(1023), "1023 B");
        assert_eq!(super::bytes(1536), "1.5 KB");
        assert_eq!(super::initials("alex kim"), "AK");
        assert_eq!(super::initials("breteus"), "BR");
    }
}
