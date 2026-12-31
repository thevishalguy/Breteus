//! systemd service states and the user's startup programs.
use breteus_ui::{gtk, gtk::{glib, prelude::*}, *};
use std::{fs, path::PathBuf};

pub fn page() -> gtk::ScrolledWindow {
    let (startup, services) = (vbox!(8;), vbox!(4;));
    let refresh = button("Refresh", &[]);
    let page = vbox!(16; label("Startup programs", &["title"]), startup, hbox!(8; expand(label("System services", &["title"])), refresh), services);
    for m in [gtk::Widget::set_margin_top, gtk::Widget::set_margin_bottom, gtk::Widget::set_margin_start, gtk::Widget::set_margin_end] { m(page.upcast_ref(), 16); }
    let load = glib::clone!(#[weak] startup, #[weak] services, move || {
        fill_startup(&startup);
        background(|| breteus_ui::run(&["systemctl", "list-units", "--type=service", "--all", "--plain", "--no-legend", "--no-pager"]), move |r| {
            clear_box(&services);
            match r {
                Err(e) => services.append(&wrapped(&e, &["error-text"])),
                Ok(text) => for line in text.lines() {
                    // UNIT LOAD ACTIVE SUB DESCRIPTION…
                    let f: Vec<&str> = line.split_ascii_whitespace().collect();
                    if f.len() < 4 { continue; }
                    let class = match f[2] { "active" => "success-text", "failed" => "error-text", _ => "muted" };
                    let name = ellipsized(f[0].trim_end_matches(".service"), &["mono"]);
                    name.set_width_chars(34);
                    let state = label(&format!("{} ({})", f[2], f[3]), &["mono", class]);
                    state.set_width_chars(20);
                    services.append(&hbox!(12; name, state, expand(ellipsized(&f[4..].join(" "), &["body-sm", "muted"]))));
                },
            }
        });
    });
    refresh.connect_clicked(glib::clone!(#[strong] load, move |_| load()));
    page.connect_map(move |_| load());
    scrolled(&page)
}

fn entries() -> Vec<(String, PathBuf)> {
    let dirs = [glib::user_config_dir().join("autostart"), PathBuf::from("/etc/xdg/autostart")];
    let mut seen: Vec<(String, PathBuf)> = Vec::new();
    for dir in dirs {
        for e in fs::read_dir(dir).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            // The user's copy hides the system one.
            if name.ends_with(".desktop") && !seen.iter().any(|s| s.0 == name) { seen.push((name, e.path())); }
        }
    }
    seen.sort();
    seen
}

pub fn fill_startup(list: &gtk::Box) {
    clear_box(list);
    for (file, path) in entries() {
        let key = glib::KeyFile::new();
        if key.load_from_file(&path, glib::KeyFileFlags::KEEP_COMMENTS | glib::KeyFileFlags::KEEP_TRANSLATIONS).is_err() { continue; }
        let group = "Desktop Entry";
        if key.boolean(group, "NoDisplay").unwrap_or(false) { continue; }
        let on = !key.boolean(group, "Hidden").unwrap_or(false);
        let switch = gtk::Switch::builder().active(on).build();
        let name = key.locale_string(group, "Name", None).map(|s| s.to_string()).unwrap_or_else(|_| file.clone());
        let detail = key.string(group, "Exec").map(|s| s.to_string()).unwrap_or_default();
        switch.connect_state_set(move |s, on| {
            key.set_boolean(group, "Hidden", !on);
            let target = glib::user_config_dir().join("autostart").join(&file);
            let saved = fs::create_dir_all(target.parent().expect("has parent")).map_err(|e| e.to_string()).and_then(|_| key.save_to_file(&target).map_err(|e| e.to_string()));
            if let Err(e) = saved { alert(window_of(s).as_ref(), "Could not change this program", &e); return glib::Propagation::Stop; }
            glib::Propagation::Proceed
        });
        list.append(&row(&name, &detail, &switch));
    }
    if list.first_child().is_none() { list.append(&label("Nothing starts automatically", &["muted"])); }
}
