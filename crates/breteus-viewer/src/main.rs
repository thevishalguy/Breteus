//! File Viewer: shows what is inside a file that no other app opens, from Windows, macOS and Linux.
//! `breteus-viewer --text FILE…` prints the same without a window.
mod formats;
mod model;
mod read;
mod text;

use breteus_ui::{gtk, gtk::{gdk, gdk_pixbuf, gio, glib, prelude::*}, *};
use read::{Body, View};
use std::{cell::{Cell, RefCell}, fs, path::{Path, PathBuf}, rc::Rc};

/// A folder for files made on the way, gone with this value.
struct Work(PathBuf);
impl Work {
    fn new() -> Result<Self, String> {
        let dir = glib::user_cache_dir().join("breteus").join(format!("viewer-{}", glib::uuid_string_random()));
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        Ok(Self(dir))
    }
}
impl Drop for Work { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }

fn main() -> glib::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "--text") { return print(&args[1..]); }
    let app = application("org.breteus.Viewer", gio::ApplicationFlags::HANDLES_OPEN | gio::ApplicationFlags::NON_UNIQUE);
    quit_shortcut(&app);
    app.connect_activate(choose);
    app.connect_open(|app, files, _| for f in files { match f.path() { Some(p) => open(app, p, String::new()), None => alert(None, "This file cannot be opened", "Copy it to this computer first.") } });
    app.run()
}

fn print(files: &[String]) -> glib::ExitCode {
    let mut code = glib::ExitCode::SUCCESS;
    for f in files {
        println!("== {f}");
        let result = Work::new().and_then(|w| read::read(Path::new(f), &w.0, "").map(|v| (v, w)));
        match result {
            Err(e) => { println!("error: {e}"); code = glib::ExitCode::FAILURE; }
            Ok((v, _work)) => {
                for (k, t) in &v.facts { println!("{k}: {t}"); }
                if !v.note.is_empty() { println!("note: {}", v.note); }
                match &v.body {
                    Body::Nothing => {}
                    Body::Text(t) | Body::Rich(t) => println!("{t}"),
                    Body::Table(_, rows) => for r in rows { println!("{}", r.join(" | ")); },
                    Body::Files(list) => for (n, s) in list { println!("{s:>12}  {n}"); },
                    Body::Pictures(p) => for p in p { println!("picture {:?}", gdk_pixbuf::Pixbuf::file_info(p).map(|i| (i.1, i.2))); },
                    Body::Model(m) => println!("model of {} triangles", m.triangles.len()),
                }
            }
        }
    }
    code
}

fn choose(app: &gtk::Application) {
    let hold = app.hold();
    gtk::FileDialog::builder().title("Open a file").build().open(gtk::Window::NONE, gio::Cancellable::NONE, glib::clone!(#[weak] app, move |r| { if let Some(p) = r.ok().and_then(|f| f.path()) { open(&app, p, String::new()); } drop(hold); }));
}

fn open(app: &gtk::Application, path: PathBuf, password: String) {
    if path.is_dir() { return launch(&["breteus-files", &path.to_string_lossy()]); }
    let hold = app.hold();
    let from = path.clone();
    background(move || Work::new().and_then(|w| read::read(&from, &w.0, &password).map(|v| (v, w, bytes(fs::metadata(&from).map_or(0, |m| m.len()))))), glib::clone!(#[weak] app, move |r: Result<(View, Work, String), String>| {
        match r { Ok((v, w, size)) => window(&app, path, v, w, &size), Err(e) => alert(None, "This file cannot be read", &e) }
        drop(hold);
    }));
}

fn window(app: &gtk::Application, path: PathBuf, view: View, work: Work, size: &str) {
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let win = gtk::ApplicationWindow::builder().application(app).title(&name).default_width(860).default_height(620).build();
    let bar = hbox!(8; icon(match view.body { Body::Files(_) => "archive", Body::Pictures(_) => "image", Body::Rich(_) | Body::Text(_) => "description", _ => "draft" }, 18), expand(ellipsized(&name, &["title"])), label(size, &["mono", "muted"]));
    bar.add_css_class("toolbar");

    if let Some(archive) = view.archive.clone() {
        let all = button("Unpack here", &[]);
        all.connect_clicked(glib::clone!(#[strong] path, move |b| unpack_all(b, archive.clone(), &path)));
        bar.append(&all);
    }
    if view.editable {
        let edit = button("Edit in Notepad", &[]);
        edit.connect_clicked(glib::clone!(#[strong] path, move |_| launch(&["breteus-notepad", &path.to_string_lossy()])));
        bar.append(&edit);
    }
    let with = button("Open with…", &[]);
    with.connect_clicked(glib::clone!(#[strong] path, move |b| open_with(b, &path)));
    bar.append(&with);

    let facts = gtk::Grid::builder().column_spacing(16).row_spacing(4).build();
    for (i, (k, v)) in view.facts.iter().enumerate() {
        facts.attach(&label(k, &["mono", "muted"]), 0, i as i32, 1, 1);
        let value = wrapped(v, &["body-sm"]);
        value.set_selectable(true);
        value.set_hexpand(true);
        facts.attach(&value, 1, i as i32, 1, 1);
    }
    let head = vbox!(8; facts);
    for m in [gtk::Widget::set_margin_top, gtk::Widget::set_margin_bottom, gtk::Widget::set_margin_start, gtk::Widget::set_margin_end] { m(head.upcast_ref(), 12); }
    if !view.note.is_empty() { head.append(&wrapped(&view.note, &["body-sm", "warning-text"])); }
    if view.locked {
        let entry = gtk::PasswordEntry::builder().show_peek_icon(true).placeholder_text("Password").build();
        let unlock = button("Unlock", &["suggested"]);
        let go = glib::clone!(#[weak] app, #[weak] win, #[weak] entry, #[strong] path, move || { win.close(); open(&app, path.clone(), entry.text().into()); });
        unlock.connect_clicked(glib::clone!(#[strong] go, move |_| go()));
        entry.connect_activate(move |_| go());
        head.append(&hbox!(8; expand(entry), unlock));
    }

    let stack = gtk::Stack::builder().vexpand(true).build();
    if let Some(w) = body(&view.body, view.archive.clone()) { stack.add_titled(&w, Some("contents"), "Contents"); }
    // The raw bytes and words of every file, read when somebody looks.
    let raw = [("words", "Text inside"), ("bytes", "Bytes")];
    for (id, title) in raw {
        let holder = gtk::ScrolledWindow::new();
        holder.connect_map(glib::clone!(#[strong] path, move |h| if h.child().is_none() {
            let h = h.clone();
            let path = path.clone();
            background(move || {
                let mut d = Vec::new();
                let most = if id == "words" { 16 << 20 } else { 64 << 10 };
                let _ = fs::File::open(path).and_then(|f| std::io::Read::read_to_end(&mut std::io::Read::take(f, most), &mut d));
                if id == "words" { text::strings(&d, read::ROWS).join("\n") } else { text::hex(&d) }
            }, move |t| h.set_child(Some(&page(&t))));
        }));
        stack.add_titled(&holder, Some(id), title);
    }
    let switch = gtk::StackSwitcher::builder().stack(&stack).halign(gtk::Align::Start).margin_start(12).margin_bottom(8).build();
    let content = vbox!(0; bar, head, switch, stack);
    win.set_child(Some(&content));
    // Pictures and unpacked files live as long as the window.
    let work = RefCell::new(Some(work));
    win.connect_destroy(move |_| { work.take(); });
    win.present();
}

fn page(text: &str) -> gtk::TextView {
    let t = gtk::TextView::builder().monospace(true).editable(false).cursor_visible(false).css_classes(["code"]).left_margin(12).right_margin(12).top_margin(8).bottom_margin(8).wrap_mode(gtk::WrapMode::WordChar).build();
    // More would take the text view minutes to lay out.
    let cut = text.char_indices().nth(2_000_000).map_or(text, |(i, _)| &text[..i]);
    t.buffer().set_text(&cut.replace('\0', ""));
    t
}

fn body(body: &Body, archive: Option<PathBuf>) -> Option<gtk::Widget> {
    let scroll = |w: &gtk::Widget| gtk::ScrolledWindow::builder().child(w).build().upcast::<gtk::Widget>();
    Some(match body {
        Body::Nothing => return None,
        Body::Text(t) => scroll(page(t).upcast_ref()),
        Body::Rich(markup) => {
            let t = page("");
            t.set_monospace(false);
            t.remove_css_class("code");
            let buffer = t.buffer();
            buffer.insert_markup(&mut buffer.start_iter(), markup);
            scroll(t.upcast_ref())
        }
        Body::Table(columns, rows) => scroll(list(columns, rows.clone(), |_| {}).upcast_ref()),
        Body::Files(files) => {
            let rows = files.iter().map(|(n, s)| vec![n.clone(), bytes(*s)]).collect();
            let names: Vec<String> = files.iter().map(|f| f.0.clone()).collect();
            scroll(list(&["File (double-click to open)", "Size"], rows, move |i| if let (Some(a), Some(n)) = (archive.clone(), names.get(i).cloned()) { open_inside(a, n) }).upcast_ref())
        }
        Body::Pictures(all) => {
            let column = vbox!(12;);
            for p in all {
                match picture(p) { Ok(t) => { let w = gtk::Picture::for_paintable(&t); w.set_can_shrink(true); w.set_content_fit(gtk::ContentFit::ScaleDown); w.set_halign(gtk::Align::Center); column.append(&w); } Err(e) => column.append(&wrapped(&e, &["error-text"])) }
            }
            let s = gtk::ScrolledWindow::builder().child(&column).hscrollbar_policy(gtk::PolicyType::Never).build();
            s.upcast()
        }
        Body::Model(m) => solid(m.triangles.clone()),
    })
}

fn picture(p: &Path) -> Result<gdk::Texture, String> {
    let b = gdk_pixbuf::Pixbuf::from_file(p).map_err(|e| e.message().to_string())?;
    let format = if b.has_alpha() { gdk::MemoryFormat::R8g8b8a8 } else { gdk::MemoryFormat::R8g8b8 };
    Ok(gdk::MemoryTexture::new(b.width(), b.height(), format, &b.read_pixel_bytes(), b.rowstride() as usize).upcast())
}

/// Table that builds only the rows on the screen.
fn list(columns: &[&str], rows: Vec<Vec<String>>, activate: impl Fn(usize) + 'static) -> gtk::ColumnView {
    let longest: Vec<usize> = (0..columns.len()).map(|i| rows.iter().take(500).filter_map(|r| r.get(i)).map(|t| t.chars().count()).max().unwrap_or(0).max(columns[i].len())).collect();
    let mut store = gio::ListStore::new::<glib::BoxedAnyObject>();
    store.extend(rows.into_iter().map(glib::BoxedAnyObject::new));
    let view = gtk::ColumnView::builder().model(&gtk::SingleSelection::new(Some(store))).show_row_separators(true).build();
    for (i, title) in columns.iter().enumerate() {
        let make = gtk::SignalListItemFactory::new();
        make.connect_setup(|_, item| if let Some(item) = item.downcast_ref::<gtk::ListItem>() { item.set_child(Some(&ellipsized("", &["body-sm"]))); });
        make.connect_bind(move |_, item| if let Some(item) = item.downcast_ref::<gtk::ListItem>() && let (Some(l), Some(row)) = (item.child().and_downcast::<gtk::Label>(), item.item().and_downcast::<glib::BoxedAnyObject>()) {
            let row = row.borrow::<Vec<String>>();
            let text = row.get(i).map_or("", String::as_str).replace(['\0', '\n', '\r'], " ");
            l.set_text(&text);
            l.set_tooltip_text((text.chars().count() > 40).then_some(&text));
        });
        // The long texts are in the last column; a list of files has them in the first. The others get what their texts need.
        let wide = if columns.len() == 2 && !columns[0].is_empty() { i == 0 } else { i + 1 == columns.len() };
        let need = longest.get(i).map_or(80, |n| (*n as i32 * 8 + 24).clamp(80, 380));
        view.append_column(&gtk::ColumnViewColumn::builder().title(*title).factory(&make).resizable(true).expand(wide).fixed_width(if wide { -1 } else { need }).build());
    }
    view.connect_activate(move |_, i| activate(i as usize));
    view
}

fn open_inside(archive: PathBuf, name: String) {
    let hold = gio::Application::default().map(|a| a.hold());
    background(move || {
        // It stays until the next start of the computer cleans the folder, as another app shows it.
        let into = glib::user_runtime_dir().join("breteus-viewer").join(glib::uuid_string_random());
        fs::create_dir_all(&into).map_err(|e| e.to_string())?;
        read::unpack(&archive, Some(&name), &into)?;
        let file = into.join(&name);
        // Never a program: nothing out of an archive runs with a double click.
        if file.is_file() { Ok(file) } else { Err("The file could not be unpacked.".to_string()) }
    }, move |r| { match r { Ok(f) => launch(&["breteus-viewer", &f.to_string_lossy()]), Err(e) => alert(None, "This file cannot be opened", &e) } drop(hold); });
}

fn unpack_all(b: &gtk::Button, archive: PathBuf, original: &Path) {
    let stem = original.file_stem().unwrap_or_default().to_string_lossy().trim_end_matches(".tar").to_string();
    let beside = original.parent().unwrap_or(Path::new("/")).to_path_buf();
    b.set_sensitive(false);
    b.set_label("Unpacking…");
    let b = b.clone();
    background(move || {
        // Next to the archive, or in Downloads where that is not allowed.
        let places = [Some(beside), glib::user_special_dir(glib::UserDirectory::Downloads), Some(glib::home_dir())];
        let mut reason = String::new();
        for place in places.into_iter().flatten() {
            let folder = (1..).map(|n| place.join(if n == 1 { stem.clone() } else { format!("{stem} ({n})") })).find(|p| !p.exists()).expect("endless");
            match fs::create_dir(&folder) { Ok(()) => return read::unpack(&archive, None, &folder).map(|_| folder.clone()).inspect_err(|_| { let _ = fs::remove_dir_all(&folder); }), Err(e) => reason = e.to_string() }
        }
        Err(reason)
    }, move |r| {
        b.set_sensitive(true);
        b.set_label("Unpack here");
        match r { Ok(f) => launch(&["breteus-files", &f.to_string_lossy()]), Err(e) => alert(window_of(&b).as_ref(), "It could not be unpacked", &e) }
    });
}

fn open_with(near: &gtk::Button, path: &Path) {
    let file = gio::File::for_path(path);
    let mut apps: Vec<_> = gio::AppInfo::all().into_iter().filter(|a| a.should_show() && (a.supports_files() || a.supports_uris())).collect();
    apps.sort_by_key(|a| a.display_name().to_lowercase());
    let names: Vec<String> = apps.iter().map(|a| a.display_name().to_string()).collect();
    let pick = gtk::DropDown::from_strings(&names.iter().map(String::as_str).collect::<Vec<_>>());
    let read = pick.clone();
    let w = window_of(near);
    dialog(w.clone().as_ref(), "File Viewer", "Open with", "", Some(pick.upcast_ref()), &[("Cancel", ""), ("Open", "suggested")], move |i| if i == Some(1) && let Some(a) = apps.get(read.selected() as usize) && let Err(e) = a.launch(std::slice::from_ref(&file), gio::AppLaunchContext::NONE) { alert(w.as_ref(), "The app did not start", e.message()); });
}

/// A model that turns with the mouse and grows with the wheel, drawn by the processor from back to front.
fn solid(mut triangles: Vec<[model::Point; 3]>) -> gtk::Widget {
    // More would no longer turn smoothly.
    const MOST: usize = 60_000;
    if triangles.len() > MOST { let step = triangles.len().div_ceil(MOST); triangles = triangles.into_iter().step_by(step).collect(); }
    let (mut low, mut high) = ([f32::MAX; 3], [f32::MIN; 3]);
    for p in triangles.iter().flatten() { for i in 0..3 { low[i] = low[i].min(p[i]); high[i] = high[i].max(p[i]); } }
    let middle: [f32; 3] = std::array::from_fn(|i| (low[i] + high[i]) / 2.0);
    let size = (0..3).map(|i| (high[i] - low[i]).powi(2)).sum::<f32>().sqrt().max(1e-6);
    for p in triangles.iter_mut().flatten() { for i in 0..3 { p[i] = (p[i] - middle[i]) / size; } }

    let look = Rc::new(Cell::new((0.6f32, 0.35f32, 1.0f32)));
    let area = gtk::DrawingArea::builder().hexpand(true).vexpand(true).focusable(true).build();
    area.update_property(&[gtk::accessible::Property::Label("3D model. Drag to turn it, scroll to change its size.")]);
    area.set_draw_func(glib::clone!(#[strong] look, move |_, cr, w, h| {
        let (turn, tilt, zoom) = look.get();
        let ((st, ct), (si, ci)) = (turn.sin_cos(), tilt.sin_cos());
        let view = |p: model::Point| { let (x, z) = (p[0] * ct + p[2] * st, p[2] * ct - p[0] * st); [x, p[1] * ci - z * si, p[1] * si + z * ci] };
        let mut all: Vec<[model::Point; 3]> = triangles.iter().map(|t| t.map(view)).collect();
        all.sort_by(|a, b| (a[0][2] + a[1][2] + a[2][2]).total_cmp(&(b[0][2] + b[1][2] + b[2][2])));
        let scale = f64::from(zoom) * f64::from(w.min(h)) * 0.95;
        let (cx, cy) = (f64::from(w) / 2.0, f64::from(h) / 2.0);
        cr.set_antialias(gtk::cairo::Antialias::Fast);
        cr.set_line_width(0.6);
        for t in all {
            let (a, b): (model::Point, model::Point) = (std::array::from_fn(|i| t[1][i] - t[0][i]), std::array::from_fn(|i| t[2][i] - t[0][i]));
            let n = [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
            let length = n.iter().map(|v| v * v).sum::<f32>().sqrt().max(1e-12);
            // Lit from the viewer's upper left; both sides of a surface count.
            let light = f64::from((n[0] * -0.35 + n[1] * 0.45 + n[2] * 0.82).abs() / length) * 0.8 + 0.15;
            cr.set_source_rgb(0.95 * light, 0.9 * light, 0.82 * light);
            for (i, p) in t.iter().enumerate() { let (x, y) = (cx + f64::from(p[0]) * scale, cy - f64::from(p[1]) * scale); if i == 0 { cr.move_to(x, y) } else { cr.line_to(x, y) } }
            cr.close_path();
            // The thin line hides the seams between neighbours.
            let _ = cr.fill_preserve();
            let _ = cr.stroke();
        }
    }));
    let start = Rc::new(Cell::new((0.0f32, 0.0f32)));
    let drag = gtk::GestureDrag::new();
    drag.connect_drag_begin(glib::clone!(#[strong] look, #[strong] start, move |_, _, _| { let l = look.get(); start.set((l.0, l.1)); }));
    drag.connect_drag_update(glib::clone!(#[weak] area, #[strong] look, move |_, x, y| { let (turn, tilt) = start.get(); look.set((turn + x as f32 / 120.0, (tilt + y as f32 / 120.0).clamp(-1.57, 1.57), look.get().2)); area.queue_draw(); }));
    area.add_controller(drag);
    let wheel = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::VERTICAL);
    wheel.connect_scroll(glib::clone!(#[weak] area, #[strong] look, #[upgrade_or] glib::Propagation::Proceed, move |_, _, dy| { let l = look.get(); look.set((l.0, l.1, (l.2 * 1.15f32.powf(-dy as f32)).clamp(0.2, 20.0))); area.queue_draw(); glib::Propagation::Stop }));
    area.add_controller(wheel);
    on_key(&area, move |area, key, _| {
        let l = look.get();
        look.set(match key { gdk::Key::Left => (l.0 - 0.15, l.1, l.2), gdk::Key::Right => (l.0 + 0.15, l.1, l.2), gdk::Key::Up => (l.0, l.1 - 0.15, l.2), gdk::Key::Down => (l.0, l.1 + 0.15, l.2), gdk::Key::plus | gdk::Key::equal => (l.0, l.1, l.2 * 1.15), gdk::Key::minus => (l.0, l.1, l.2 / 1.15), _ => return false });
        area.queue_draw();
        true
    });
    area.upcast()
}
