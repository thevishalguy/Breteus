//! Wallpaper, accent, fonts, taskbar, and the raw TOML editor.
use crate::{choice, heading, save, slider};
use breteus_config::{Config, Fit, Position, parse_hex};
use breteus_ui::{gtk, gtk::{gdk, gdk_pixbuf, gio, glib, prelude::*}, *};
use std::{path::{Path, PathBuf}, rc::Rc};

const SHIPPED: &str = "/usr/share/backgrounds/breteus";
fn own() -> PathBuf { glib::user_data_dir().join("breteus/wallpapers") }

pub fn page() -> gtk::Widget {
    let c = config();
    let papers = gtk::FlowBox::builder().max_children_per_line(5).min_children_per_line(3).column_spacing(8).row_spacing(8).selection_mode(gtk::SelectionMode::None).homogeneous(true).build();
    fill_papers(&papers);
    on_config(glib::clone!(#[weak] papers, move |_| fill_papers(&papers)));
    let add = button("Add image…", &[]);
    add.connect_clicked(glib::clone!(#[weak] papers, move |b| {
        let filter = gtk::FileFilter::new();
        filter.set_name(Some("Images"));
        for t in ["image/png", "image/jpeg", "image/webp"] { filter.add_mime_type(t); }
        let b = b.clone();
        gtk::FileDialog::builder().title("Choose a wallpaper").default_filter(&filter).build().open(window_of(&b).as_ref(), gio::Cancellable::NONE, move |r| {
            let Some(path) = r.ok().and_then(|f| f.path()) else { return };
            background(move || import(&path), move |r| match r {
                Ok(p) => { save(&b, |c| c.appearance.wallpaper = p.to_string_lossy().into()); fill_papers(&papers); }
                Err(e) => alert(window_of(&b).as_ref(), "This image cannot be used", &e),
            });
        });
    }));
    let video = button("Add video…", &[]);
    video.connect_clicked(glib::clone!(#[weak] papers, move |b| {
        let filter = gtk::FileFilter::new();
        filter.set_name(Some("Videos"));
        filter.add_mime_type("video/*");
        let b = b.clone();
        gtk::FileDialog::builder().title("Choose a video").default_filter(&filter).build().open(window_of(&b).as_ref(), gio::Cancellable::NONE, move |r| {
            let Some(path) = r.ok().and_then(|f| f.path()) else { return };
            let text = b.label();
            b.set_label("Preparing the video…");
            b.set_sensitive(false);
            background(move || import_video(&path), move |r| {
                b.set_sensitive(true);
                b.set_label(text.as_deref().unwrap_or_default());
                match r {
                    Ok(p) => { save(&b, |c| c.appearance.wallpaper = p.to_string_lossy().into()); fill_papers(&papers); }
                    Err(e) => alert(window_of(&b).as_ref(), "This video cannot be used", &e),
                }
            });
        });
    }));
    let fits = [("Fill", Fit::Fill), ("Fit", Fit::Fit), ("Center", Fit::Center), ("Span all displays", Fit::Span)];
    let fit = choice(&fits, fits.iter().position(|f| f.1 == c.appearance.wallpaper_fit).unwrap_or(0), |w, v| save(w, |c| c.appearance.wallpaper_fit = v));
    let scrim = slider(0.0, 1.0, 0.05, c.appearance.scrim, |w, v| save(w, |c| c.appearance.scrim = v));

    let presets = hbox!(8;);
    for (name, hex) in breteus_theme::ACCENT_PRESETS {
        let swatch = gtk::DrawingArea::builder().content_width(26).content_height(26).build();
        swatch.set_draw_func(move |_, cr, _, _| { let c = gdk::RGBA::parse(hex).unwrap_or(gdk::RGBA::WHITE); cr.set_source_rgb(c.red().into(), c.green().into(), c.blue().into()); let _ = cr.paint(); });
        let b = gtk::Button::builder().child(&swatch).css_classes(["icon"]).tooltip_text(name).build();
        b.update_property(&[gtk::accessible::Property::Label(name)]);
        b.connect_clicked(move |b| save(b, |c| c.appearance.accent = hex.into()));
        presets.append(&b);
    }
    let hex = gtk::Entry::builder().text(&c.appearance.accent).width_chars(9).max_length(7).build();
    hex.connect_activate(|e| {
        let text = e.text().trim().to_uppercase();
        let text = if text.starts_with('#') { text } else { format!("#{text}") };
        if parse_hex(&text).is_some() { save(e, |c| c.appearance.accent = text); } else { alert(window_of(e).as_ref(), "Not a colour", "Use the form #RRGGBB."); }
    });
    // GTK's picker offers a hue/saturation/value area plus hex and RGB entry.
    let picker = gtk::ColorDialogButton::new(Some(gtk::ColorDialog::builder().title("Accent colour").with_alpha(false).build()));
    let shown = Rc::new(std::cell::Cell::new(false));
    picker.connect_rgba_notify(glib::clone!(#[strong] shown, move |p| if !shown.get() {
        let c = p.rgba();
        let n = |v: f32| (v * 255.0).round() as u8;
        save(p, |k| k.appearance.accent = format!("#{:02X}{:02X}{:02X}", n(c.red()), n(c.green()), n(c.blue())));
    }));
    on_config(glib::clone!(#[weak] hex, #[weak] picker, move |c| {
        hex.set_text(&c.appearance.accent);
        if let Ok(rgba) = gdk::RGBA::parse(&c.appearance.accent) { shown.set(true); picker.set_rgba(&rgba); shown.set(false); }
    }));
    presets.append(&hex);
    presets.append(&picker);

    let scale = slider(0.75, 2.0, 0.05, c.appearance.text_scale, |w, v| save(w, |c| c.appearance.text_scale = v));
    let animations = gtk::Switch::builder().active(c.appearance.animations).build();
    animations.connect_active_notify(|s| { let on = s.is_active(); save(s, |c| c.appearance.animations = on) });
    let families: Vec<String> = { let mut f: Vec<String> = animations.pango_context().list_families().iter().map(|f| f.name().to_string()).collect(); f.sort(); f };
    let mono: Vec<String> = { let mut f: Vec<String> = animations.pango_context().list_families().iter().filter(|f| f.is_monospace()).map(|f| f.name().to_string()).collect(); f.sort(); f };
    let font = |list: &[String], now: &str, set: fn(&mut Config, String)| {
        let o: Vec<(&str, String)> = list.iter().map(|f| (f.as_str(), f.clone())).collect();
        let d = choice(&o, list.iter().position(|f| f == now).unwrap_or(0), move |w, v| save(w, |c| set(c, v)));
        d.set_enable_search(true);
        d
    };
    let ui_font = font(&families, &c.appearance.ui_font, |c, v| c.appearance.ui_font = v);
    let mono_font = font(&mono, &c.appearance.mono_font, |c, v| c.appearance.mono_font = v);

    let spots = [("Bottom", Position::Bottom), ("Top", Position::Top), ("Left", Position::Left), ("Right", Position::Right)];
    let position = choice(&spots, spots.iter().position(|p| p.1 == c.taskbar.position).unwrap_or(0), |w, v| save(w, |c| c.taskbar.position = v));
    let hide = gtk::Switch::builder().active(c.taskbar.autohide).build();
    hide.connect_active_notify(|s| { let on = s.is_active(); save(s, |c| c.taskbar.autohide = on) });
    let opacity = slider(0.3, 1.0, 0.05, c.taskbar.opacity, |w, v| save(w, |c| c.taskbar.opacity = v));

    vbox!(8; hbox!(8; expand(heading("Wallpaper")), add, video), papers, wrapped("A video plays without sound and repeats; its first minute is used. It stops while a window fills the screen. It keeps the processor busy, so choose a picture if the computer feels slow.", &["body-sm", "muted"]), row("Placement", "Used on the desktop and the lock screen", &fit), row("Dimming", "Darkness over the desktop picture", &scrim),
        heading("Accent colour"), row("Primary accent", "Applies everywhere at once", &presets),
        heading("Text and motion"), row("Text size", "", &scale), row("Interface font", "", &ui_font), row("Terminal and code font", "", &mono_font), row("Animations", if drawn_by_processor() { "Off for now: the processor draws the screen here, and motion would slow it down" } else { "" }, &animations),
        heading("Taskbar"), row("Position", "", &position), row("Hide automatically", "Move the pointer to the edge to show it", &hide), row("Opacity", "", &opacity)).upcast()
}

fn fill_papers(papers: &gtk::FlowBox) {
    let mut files: Vec<PathBuf> = [Path::new(SHIPPED), &own()].iter().flat_map(|d| std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path())).filter(|p| p.is_file() && !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'))).collect();
    files.sort();
    let current = config().appearance.wallpaper.clone();
    let key = format!("{current}{files:?}");
    if papers.widget_name() == key { return; }
    papers.set_widget_name(&key);
    papers.remove_all();
    for f in files {
        let picture = gtk::Picture::builder().content_fit(gtk::ContentFit::Cover).can_shrink(true).width_request(130).height_request(74).build();
        let path = breteus_config::still(&f.to_string_lossy());
        background(move || { let b = gdk_pixbuf::Pixbuf::from_file_at_scale(path, 260, 148, true).ok()?; Some((b.read_pixel_bytes(), b.has_alpha(), b.width(), b.height(), b.rowstride())) },
            glib::clone!(#[weak] picture, move |r| if let Some((data, alpha, w, h, stride)) = r {
                picture.set_paintable(Some(&gdk::MemoryTexture::new(w, h, if alpha { gdk::MemoryFormat::R8g8b8a8 } else { gdk::MemoryFormat::R8g8b8 }, &data, stride as usize)));
            }));
        let name = f.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let face = gtk::Overlay::builder().child(&picture).build();
        if breteus_config::is_video(&f.to_string_lossy()) { let i = icon("movie", 18); i.set_halign(gtk::Align::End); i.set_valign(gtk::Align::End); face.add_overlay(&i); }
        let b = gtk::Button::builder().child(&face).tooltip_text(&name).css_classes(if f.to_string_lossy() == current { vec!["card", "selected"] } else { vec!["card"] }).build();
        b.update_property(&[gtk::accessible::Property::Label(&name)]);
        b.connect_clicked(move |b| { let p = f.to_string_lossy().into_owned(); save(b, |c| c.appearance.wallpaper = p); });
        papers.append(&b);
    }
}

/// Convert to a small silent video that every Breteus computer can play without effort, and keep one frame of it as a picture.
fn import_video(path: &Path) -> Result<PathBuf, String> {
    let work = glib::user_cache_dir().join(format!("breteus/video-{}", std::process::id()));
    std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
    let result = convert_video(path, &work);
    let _ = std::fs::remove_dir_all(&work);
    result
}
fn convert_video(path: &Path, work: &Path) -> Result<PathBuf, String> {
    // Without a graphics chip the processor draws every frame, so fewer and smaller ones.
    let rate = video_rate();
    let (width, height, bits) = if drawn_by_processor() { (960, 540, 1500) } else { (1920, 1080, 6000) };
    let movie = work.join("movie.webm");
    // VLC reads every format there is. The names in its options must be plain, which the ones in this folder are.
    run(&["cvlc", "-I", "dummy", "--no-audio", "--no-sub-autodetect-file", "--run-time=60", "--play-and-exit", "--no-metadata-network-access",
        &format!("--sout=#transcode{{vcodec=VP80,vb={bits},fps={rate},maxwidth={width},maxheight={height},acodec=none,scodec=none}}:std{{access=file,mux=avformat{{mux=webm}},dst={}}}", movie.display()),
        &gio::File::for_path(path).uri(), "vlc://quit"])?;
    if std::fs::metadata(&movie).map_or(0, |m| m.len()) < 1000 { return Err("It has no picture that could be read.".into()); }
    // The first frame of many videos is black, so the one after two seconds is better.
    run(&["gst-launch-1.0", "-q", "filesrc", &format!("location={}", movie.display()), "!", "matroskademux", "!", "vp8dec", "!", "videorate", "!", "video/x-raw,framerate=1/2", "!", "videoconvert", "!", "jpegenc", "!", "multifilesink", &format!("location={}/%d.jpg", work.display())])?;
    let frame = [work.join("1.jpg"), work.join("0.jpg")].into_iter().find(|p| p.exists()).ok_or("It has no picture that could be read.")?;
    std::fs::create_dir_all(own()).map_err(|e| e.to_string())?;
    let out = own().join(format!("{}.webm", path.file_stem().unwrap_or_default().to_string_lossy().trim_start_matches('.')));
    std::fs::copy(frame, breteus_config::still(&out.to_string_lossy())).and_then(|_| std::fs::copy(&movie, &out)).map_err(|e| e.to_string())?;
    Ok(out)
}

/// Decode, shrink to at most 2560×1600 and store as PNG, so every session loads it quickly.
fn import(path: &Path) -> Result<PathBuf, String> {
    let (_, w, h) = gdk_pixbuf::Pixbuf::file_info(path).ok_or("It is not a PNG, JPEG or WebP image.")?;
    let image = if w > 2560 || h > 1600 { gdk_pixbuf::Pixbuf::from_file_at_scale(path, 2560, 1600, true) } else { gdk_pixbuf::Pixbuf::from_file(path) }.map_err(|e| e.message().to_string())?;
    let image = image.apply_embedded_orientation().unwrap_or(image);
    std::fs::create_dir_all(own()).map_err(|e| e.to_string())?;
    let out = own().join(format!("{}.png", path.file_stem().unwrap_or_default().to_string_lossy()));
    image.savev(&out, "png", &[]).map_err(|e| e.message().to_string())?;
    Ok(out)
}

pub fn advanced() -> gtk::Widget {
    let text = gtk::TextView::builder().monospace(true).css_classes(["code"]).left_margin(8).top_margin(8).bottom_margin(8).vexpand(true).build();
    let state = wrapped("", &["mono"]);
    let (apply, revert, reset) = (button("Apply", &["suggested"]), button("Revert", &[]), button("Reset to default", &["destructive"]));
    let buffer = text.buffer();
    let content = |b: &gtk::TextBuffer| b.text(&b.start_iter(), &b.end_iter(), false).to_string();
    buffer.connect_changed(glib::clone!(#[weak] state, #[weak] apply, move |b| {
        let r = Config::parse(&content(b));
        state.set_text(&match &r { Ok(_) => "Valid".to_string(), Err(e) => e.trim().to_string() });
        state.set_css_classes(&["mono", if r.is_ok() { "success-text" } else { "error-text" }]);
        apply.set_sensitive(r.is_ok());
    }));
    buffer.set_text(&config().to_toml());
    revert.connect_clicked(glib::clone!(#[weak] buffer, move |_| buffer.set_text(&config().to_toml())));
    apply.connect_clicked(glib::clone!(#[weak] buffer, move |b| if let Ok(new) = Config::parse(&content(&buffer)) { save(b, |c| *c = new); }));
    reset.connect_clicked(glib::clone!(#[weak] buffer, move |b| {
        let b = b.clone();
        confirm(window_of(&b).as_ref(), "Reset all settings?", "Appearance, taskbar, input and display settings return to their defaults.", "Reset", glib::clone!(#[weak] buffer, #[strong] b, move || {
            // Without a user file the system defaults apply.
            if let Err(e) = std::fs::remove_file(Config::user_file()) && e.kind() != std::io::ErrorKind::NotFound { alert(window_of(&b).as_ref(), "Could not reset", &e.to_string()); }
            reload_config();
            buffer.set_text(&config().to_toml());
        }));
    }));
    let frame = gtk::ScrolledWindow::builder().child(&text).min_content_height(420).vexpand(true).css_classes(["panel"]).build();
    vbox!(8; heading("Configuration file"), label(&Config::user_file().to_string_lossy(), &["mono", "muted"]), frame, state, hbox!(8; reset, spacer(), revert, apply)).upcast()
}
