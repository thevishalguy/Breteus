//! Voice Recorder: the microphone, through PipeWire, into WAV files.
mod wav;

use breteus_ui::{gtk, gtk::{gio, glib, prelude::*}, *};
use std::{cell::{Cell, RefCell}, fs, io::Read, path::{Path, PathBuf}, process::{Child, Command, Stdio}, rc::Rc, sync::{Arc, atomic::{AtomicBool, Ordering}}};

fn main() -> glib::ExitCode {
    let app = application("org.breteus.Recorder", gio::ApplicationFlags::FLAGS_NONE);
    quit_shortcut(&app);
    app.connect_activate(|app| match app.windows().first() { Some(w) => w.present(), None => window(app) });
    app.run()
}

fn folder() -> PathBuf { glib::user_special_dir(glib::UserDirectory::Music).unwrap_or_else(glib::home_dir).join("Recordings") }
fn clock(seconds: f64) -> String { let s = seconds as u64; if s < 3600 { format!("{:02}:{:02}", s / 60, s % 60) } else { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } }

/// A running recording. The microphone process ends it: once it is stopped, the thread completes the file.
struct Take { process: Child, paused: Arc<AtomicBool> }

enum News { Sound { seconds: f64, level: f64 }, Finished(Result<(), String>) }

fn record(to: PathBuf) -> Result<(Take, async_channel::Receiver<News>), String> {
    let mut process = Command::new("pw-record").args(["--raw", "--format", "s16", "--rate", &wav::RATE.to_string(), "--channels", "1", "-"]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e| e.to_string())?;
    let mut sound = process.stdout.take().expect("piped");
    let mut file = wav::Writer::create(&to).map_err(|e| e.to_string())?;
    let paused = Arc::new(AtomicBool::new(false));
    let (tx, rx) = async_channel::unbounded();
    let quiet = paused.clone();
    std::thread::spawn(move || {
        // A twentieth of a second at a time.
        let mut buffer = vec![0u8; wav::RATE as usize / 20 * 2];
        let result = (|| -> std::io::Result<()> {
            loop {
                let mut n = 0;
                while n < buffer.len() { match sound.read(&mut buffer[n..])? { 0 => break, r => n += r } }
                if n == 0 { return file.finish(); }
                let paused = quiet.load(Ordering::Relaxed);
                if !paused { file.write(&buffer[..n & !1])?; }
                let _ = tx.send_blocking(News::Sound { seconds: file.seconds(), level: if paused { 0.0 } else { wav::level(&buffer[..n]) } });
            }
        })();
        let _ = tx.send_blocking(News::Finished(result.map_err(|e| e.to_string())));
    });
    Ok((Take { process, paused }, rx))
}

fn window(app: &gtk::Application) {
    let win = gtk::ApplicationWindow::builder().application(app).title("Voice Recorder").default_width(560).default_height(560).build();
    let time = label("00:00", &["display"]);
    time.set_xalign(0.5);
    let meter = gtk::ProgressBar::builder().hexpand(true).build();
    meter.update_property(&[gtk::accessible::Property::Label("Microphone level")]);
    let state = wrapped("Ready", &["muted"]);
    state.set_xalign(0.5);
    state.set_justify(gtk::Justification::Center);
    let start = button("Record", &["suggested"]);
    let pause = button("Pause", &[]);
    pause.set_sensitive(false);
    let controls = hbox!(8; start, pause);
    controls.set_halign(gtk::Align::Center);
    let list = vbox!(4;);
    let content = vbox!(12; time, meter, state, controls, label("RECORDINGS", &["label", "muted"]), scrolled(&list));
    content.add_css_class("auth");
    win.set_child(Some(&content));

    let take: Rc<RefCell<Option<Take>>> = Rc::default();
    let closing = Rc::new(Cell::new(false));
    fill(&list);

    let stop = Rc::new(glib::clone!(#[strong] take, move || if let Some(t) = take.borrow_mut().as_mut() { let _ = t.process.kill(); }));
    start.connect_clicked(glib::clone!(#[strong] take, #[strong] stop, #[strong] closing, #[weak] win, #[weak] time, #[weak] meter, #[weak] state, #[weak] pause, #[weak] list, move |start| {
        if take.borrow().is_some() { return stop(); }
        // Without one, PipeWire would wait for a microphone forever.
        if run(&["wpctl", "inspect", "@DEFAULT_AUDIO_SOURCE@"]).is_err() { return alert(Some(win.upcast_ref()), "No microphone found", "Plug one in, or choose it in Settings > Sound. In VirtualBox, switch on Devices > Audio > Audio Input."); }
        let name = glib::DateTime::now_local().and_then(|t| t.format("Recording %Y-%m-%d %H-%M-%S.wav")).unwrap_or_else(|_| "Recording.wav".into());
        let path = folder().join(name);
        let (t, news) = match fs::create_dir_all(folder()).map_err(|e| e.to_string()).and_then(|_| record(path.clone())) { Ok(r) => r, Err(e) => return alert(Some(win.upcast_ref()), "Recording did not start", &e) };
        take.replace(Some(t));
        start.set_label("Stop");
        pause.set_sensitive(true);
        state.set_text("Recording");
        let (take, closing, start) = (take.clone(), closing.clone(), start.clone());
        glib::spawn_future_local(async move {
            while let Ok(n) = news.recv().await {
                match n {
                    News::Sound { seconds, level } => { time.set_text(&clock(seconds)); meter.set_fraction(level); }
                    News::Finished(r) => {
                        if let Some(mut t) = take.take() { let _ = t.process.wait(); }
                        if let Err(e) = r { alert(Some(win.upcast_ref()), "The recording is incomplete", &e); }
                        start.set_label("Record");
                        pause.set_label("Pause");
                        pause.set_sensitive(false);
                        meter.set_fraction(0.0);
                        state.set_text(&format!("Saved in {}", folder().display()));
                        fill(&list);
                        if closing.get() { win.destroy(); }
                    }
                }
            }
        });
    }));
    pause.connect_clicked(glib::clone!(#[strong] take, #[weak] state, move |b| if let Some(t) = take.borrow().as_ref() {
        let on = !t.paused.fetch_xor(true, Ordering::Relaxed);
        b.set_label(if on { "Continue" } else { "Pause" });
        state.set_text(if on { "Paused" } else { "Recording" });
    }));
    // Closing the window completes the recording first.
    win.connect_close_request(move |_| if take.borrow().is_some() { closing.set(true); stop(); glib::Propagation::Stop } else { glib::Propagation::Proceed });
    win.present();
}

fn fill(list: &gtk::Box) {
    clear_box(list);
    let mut files: Vec<PathBuf> = fs::read_dir(folder()).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "wav")).collect();
    files.sort_by_key(|p| std::cmp::Reverse(p.metadata().and_then(|m| m.modified()).ok()));
    if files.is_empty() { list.append(&label("Nothing recorded yet", &["muted"])); }
    for p in files {
        let name = p.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let actions = hbox!(8;);
        let add = |text: &str, class: &str, act: Box<dyn Fn(&gtk::Button, &Path)>| { let (b, p) = (button(text, &[class]), p.clone()); b.connect_clicked(move |b| act(b, &p)); actions.append(&b); };
        add("Play", "suggested", Box::new(|b, p| if let Err(e) = gio::AppInfo::launch_default_for_uri(&gio::File::for_path(p).uri(), gio::AppLaunchContext::NONE) { alert(window_of(b).as_ref(), "No app can play this", e.message()) }));
        let shown = name.clone();
        add("Rename", "plain", Box::new(glib::clone!(#[weak] list, move |b, p| {
            let (from, list, win) = (p.to_path_buf(), list.clone(), window_of(b));
            prompt(window_of(b).as_ref(), "Rename", &shown, "Rename", move |name| {
                let to = from.with_file_name(format!("{name}.wav"));
                if name.contains('/') || to.exists() { return alert(win.as_ref(), "Choose another name", "It is taken or contains /."); }
                if let Err(e) = fs::rename(&from, to) { alert(win.as_ref(), "Not renamed", &e.to_string()); }
                fill(&list);
            });
        })));
        add("Delete", "destructive", Box::new(glib::clone!(#[weak] list, move |b, p| { if let Err(e) = gio::File::for_path(p).trash(gio::Cancellable::NONE) { alert(window_of(b).as_ref(), "Not deleted", e.message()); } fill(&list); })));
        list.append(&row(&name, &wav::seconds(&p).map(clock).unwrap_or_default(), &actions));
    }
}
