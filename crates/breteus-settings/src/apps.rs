//! Installed apps, default apps and startup items.
use crate::{heading, job};
use breteus_ipc::Request;
use breteus_ui::{gtk, gtk::{gio, glib, prelude::*}, *};
use std::{collections::HashMap, path::{Path, PathBuf}, rc::Rc};

enum Origin { Deb(String), Flatpak(String), AppImage, Web, Windows, User, System }

/// Packages that brought these launchers. One question for all: each takes a second on a slow disk.
fn packages(files: &[&Path]) -> HashMap<PathBuf, String> {
    // It fails when one file belongs to no package, and still answers for the others.
    let out = std::process::Command::new("dpkg-query").arg("-S").args(files).env("LC_ALL", "C.UTF-8").output();
    owners(&out.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default())
}
fn owners(text: &str) -> HashMap<PathBuf, String> {
    text.lines().filter(|l| !l.starts_with("diversion ")).filter_map(|l| l.split_once(": ")).map(|(p, f)| (f.into(), p.split([':', ',']).next().unwrap_or(p).into())).collect()
}

/// Where a launcher came from decides how it is removed.
fn origin(file: &Path, packages: &HashMap<PathBuf, String>) -> Origin {
    let text = file.to_string_lossy();
    let id = file.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    if text.contains("/flatpak/exports/") { return Origin::Flatpak(id); }
    if file.starts_with(glib::user_data_dir()) {
        return if text.contains("/applications/wine/") { Origin::Windows } else if id.starts_with("appimage-") { Origin::AppImage } else if id.starts_with("chrome-") { Origin::Web } else { Origin::User };
    }
    packages.get(file).map_or(Origin::System, |p| Origin::Deb(p.clone()))
}
/// Unquote the program in an Exec line that Breteus wrote itself.
fn program(exec: &str) -> Option<PathBuf> { glib::shell_parse_argv(exec).ok()?.first().map(|p| PathBuf::from(p.to_string_lossy().replace("%%", "%"))) }

pub fn page() -> gtk::Widget {
    let list = vbox!(4;);
    // The list's name is what the filter field holds; it also applies to rows that come later.
    list.set_widget_name("");
    fill(&list);
    let find = gtk::SearchEntry::builder().placeholder_text("Filter apps").build();
    find.connect_search_changed(glib::clone!(#[weak] list, move |e| {
        let q = e.text().to_lowercase();
        let mut c = list.first_child();
        while let Some(w) = c { w.set_visible(w.widget_name().contains(&q)); c = w.next_sibling(); }
        list.set_widget_name(&q);
    }));
    // Apps installed while this page is open appear by themselves.
    let watch = gio::AppInfoMonitor::get();
    let id = watch.connect_changed(glib::clone!(#[weak] list, move |_| fill(&list)));
    let id = std::cell::Cell::new(Some(id));
    list.connect_destroy(move |_| if let Some(id) = id.take() { watch.disconnect(id); });

    let page = vbox!(8; heading("Default apps"));
    for (title, types) in [("Web browser", &["x-scheme-handler/https", "x-scheme-handler/http", "text/html"][..]), ("Text files", &["text/plain"]), ("Folders", &["inode/directory"]), ("Pictures", &["image/png", "image/jpeg", "image/webp"]),
        ("Video", &["video/mp4", "video/webm", "video/x-matroska"]), ("Music", &["audio/mpeg", "audio/flac", "audio/ogg"]), ("PDF", &["application/pdf"])] {
        page.append(&row(title, "", &default_app(types)));
    }
    page.append(&heading("Open at login"));
    page.append(&startup());
    page.append(&hbox!(8; expand(heading("Installed apps")), find));
    page.append(&list);
    page.upcast()
}

fn default_app(types: &'static [&'static str]) -> gtk::Widget {
    let mut all = gio::AppInfo::all_for_type(types[0]);
    // The system default may be an app that opens this type without announcing it.
    if let Some(d) = gio::AppInfo::default_for_type(types[0], false) && !all.iter().any(|a| a.id() == d.id()) { all.push(d); }
    if all.is_empty() { return label("No app installed", &["muted"]).upcast(); }
    let now = gio::AppInfo::default_for_type(types[0], false).and_then(|a| a.id());
    let names: Vec<_> = all.iter().map(|a| a.name()).collect();
    let options: Vec<(&str, gio::AppInfo)> = names.iter().map(|n| n.as_str()).zip(all.iter().cloned()).collect();
    crate::choice(&options, all.iter().position(|a| a.id() == now).unwrap_or(0), move |w, a| for t in types {
        if let Err(e) = a.set_as_default_for_type(t) { alert(window_of(w).as_ref(), "Default not changed", e.message()); break; }
    }).upcast()
}

fn fill(list: &gtk::Box) {
    let mut apps: Vec<(String, PathBuf, String)> = gio::AppInfo::all().into_iter().filter(|a| a.should_show()).filter_map(|a| {
        let d = a.downcast::<gio_unix::DesktopAppInfo>().ok()?;
        // GIO overlooks changes in subfolders, where Windows programs have their launchers.
        Some((d.name().to_string(), d.filename().filter(|f| f.exists())?, d.commandline().map(|c| c.to_string_lossy().into_owned()).unwrap_or_default()))
    }).collect();
    apps.sort_by_key(|a| a.0.to_lowercase());
    background(move || {
        let packages = packages(&apps.iter().map(|a| a.1.as_path()).collect::<Vec<_>>());
        apps.into_iter().map(|a| { let o = origin(&a.1, &packages); (a, o) }).collect::<Vec<_>>()
    }, glib::clone!(#[weak] list, move |apps: Vec<((String, PathBuf, String), Origin)>| {
        clear_box(&list);
        for ((name, file, exec), origin) in apps {
            let kind = match &origin { Origin::Deb(p) => format!("Package {p}"), Origin::Flatpak(i) => format!("Flatpak {i}"), Origin::AppImage => "AppImage".into(), Origin::Web => "Chrome web app".into(), Origin::Windows => "Windows program".into(), Origin::User => "Personal launcher".into(), Origin::System => "Part of Breteus".into() };
            let own = matches!(origin, Origin::System) || matches!(&origin, Origin::Deb(p) if ["labwc", "foot"].contains(&p.as_str()));
            let remove = button(if matches!(origin, Origin::Web) { "Manage in Chrome" } else { "Uninstall" }, if matches!(origin, Origin::Web) { &[] } else { &["destructive"] });
            remove.set_visible(!own);
            let origin = Rc::new(origin);
            let title = name.clone();
            remove.connect_clicked(glib::clone!(#[weak] list, move |b| {
                // Chrome tracks its own web apps; deleting the launcher would leave the app installed.
                if matches!(*origin, Origin::Web) { return launch(&["google-chrome", "chrome://apps"]); }
                let (origin, file, exec, b2) = (origin.clone(), file.clone(), exec.clone(), b.clone());
                confirm(window_of(b).as_ref(), &format!("Uninstall {title}?"), "Your documents are kept.", "Uninstall", glib::clone!(#[weak] list, move || uninstall(&b2, &origin, &file, &exec, &list)));
            }));
            let r = row(&name, &kind, &remove);
            r.set_widget_name(&name.to_lowercase());
            r.set_visible(name.to_lowercase().contains(list.widget_name().as_str()));
            list.append(&r);
        }
    }));
}

fn uninstall(near: &gtk::Button, origin: &Origin, file: &Path, exec: &str, list: &gtk::Box) {
    let (w, list) = (window_of(near), list.clone());
    let finish = move |r: Result<(), String>| { if let Err(e) = r { alert(w.as_ref(), "Not uninstalled", &e); } fill(&list); };
    match origin {
        Origin::Deb(name) => job(near, "Uninstall", Request::RemovePackage { name: name.clone() }, move |ok| if ok { finish(Ok(())) }),
        Origin::Flatpak(id) => { near.set_sensitive(false); let id = id.clone(); background(move || run(&["flatpak", "uninstall", "--noninteractive", &id]).map(drop), finish) }
        Origin::Windows => { near.set_sensitive(false); let file = file.to_path_buf(); background(move || uninstall_windows(&file), finish) }
        _ => {
            // Only ever delete the program inside ~/Applications, whatever the launcher says.
            let app = matches!(origin, Origin::AppImage).then(|| program(exec)).flatten().filter(|p| p.parent() == Some(&glib::home_dir().join("Applications")));
            finish(app.map_or(Ok(()), std::fs::remove_file).and_then(|_| std::fs::remove_file(file)).map_err(|e| e.to_string()));
        }
    }
}

/// Key of the installed Windows program that a launcher belongs to, from lines of `key|||name`. The launcher's own name and its folder's tell.
fn windows_entry(list: &str, names: &[String]) -> Option<String> {
    let plain = |t: &str| t.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
    let entries: Vec<(&str, String)> = list.lines().filter_map(|l| l.split_once("|||")).map(|(k, n)| (k, plain(n))).collect();
    names.iter().map(|n| plain(n)).filter(|n| n.len() > 1).find_map(|n| entries.iter().find(|(_, e)| !e.is_empty() && (e.starts_with(&n) || n.starts_with(e.as_str())))).map(|e| e.0.trim().to_string())
}
/// Run the program's own uninstaller, which may ask questions.
fn uninstall_windows(file: &Path) -> Result<(), String> {
    let name = |p: Option<&Path>| p.and_then(Path::file_stem).unwrap_or_default().to_string_lossy().into_owned();
    let names = [name(Some(file)), name(file.parent()).replace("Programs", "")];
    let list = || run_wine(&["wine", "uninstaller", "--list"]);
    // Without a match, Wine's own list of programs lets the user choose.
    let Some(key) = windows_entry(&list()?, &names) else { return run_wine(&["wine", "uninstaller"]).map(drop) };
    run_wine(&["wine", "uninstaller", "--remove", &key])?;
    // Many uninstallers go on in a second process after the first one ends.
    for _ in 0..60 {
        if windows_entry(&list()?, &names).is_none() { break; }
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
    // Removes the launchers whose programs are gone.
    run_wine(&["wine", "winemenubuilder", "-r"]).map(drop)
}

// ---- Startup ----

const GROUP: &str = "Desktop Entry";
fn startup() -> gtk::Box {
    let list = vbox!(4;);
    fill_startup(&list);
    let add = button("Add app…", &[]);
    add.set_halign(gtk::Align::Start);
    add.connect_clicked(glib::clone!(#[weak] list, move |b| {
        let mut apps: Vec<_> = gio::AppInfo::all().into_iter().filter(|a| a.should_show()).filter_map(|a| a.downcast::<gio_unix::DesktopAppInfo>().ok()).collect();
        apps.sort_by_key(|a| a.name().to_lowercase());
        let names: Vec<String> = apps.iter().map(|a| a.name().to_string()).collect();
        let pick = gtk::DropDown::from_strings(&names.iter().map(String::as_str).collect::<Vec<_>>());
        let (read, w) = (pick.clone(), window_of(b));
        dialog(window_of(b).as_ref(), "Startup", "Open an app at login", "", Some(pick.upcast_ref()), &[("Cancel", ""), ("Add", "suggested")], glib::clone!(#[weak] list, move |i| if i == Some(1) && let Some(file) = apps.get(read.selected() as usize).and_then(|a| a.filename()) {
            let dir = glib::user_config_dir().join("autostart");
            let r = std::fs::create_dir_all(&dir).and_then(|_| std::fs::copy(&file, dir.join(file.file_name().unwrap_or_default())));
            if let Err(e) = r { alert(w.as_ref(), "Could not add the app", &e.to_string()); }
            fill_startup(&list);
        }));
    }));
    vbox!(8; list, add)
}

fn fill_startup(list: &gtk::Box) {
    clear_box(list);
    let own = glib::user_config_dir().join("autostart");
    let mut seen = std::collections::BTreeMap::new();
    // The user's copy of a file replaces the system one of the same name.
    for d in [PathBuf::from("/etc/xdg/autostart"), own.clone()] {
        for e in std::fs::read_dir(d).into_iter().flatten().flatten().filter(|e| e.path().extension().is_some_and(|x| x == "desktop")) { seen.insert(e.file_name(), e.path()); }
    }
    for (file, path) in seen {
        let key = glib::KeyFile::new();
        if key.load_from_file(&path, glib::KeyFileFlags::KEEP_TRANSLATIONS).is_err() { continue; }
        if key.boolean(GROUP, "NoDisplay").unwrap_or(false) || key.string_list(GROUP, "OnlyShowIn").is_ok_and(|l| !l.iter().any(|x| x == "Breteus")) { continue; }
        let name = key.string(GROUP, "Name").map_or(file.to_string_lossy().into_owned(), |n| n.to_string());
        let sw = gtk::Switch::builder().active(!key.boolean(GROUP, "Hidden").unwrap_or(false)).build();
        let target = own.join(&file);
        sw.connect_active_notify(move |s| {
            key.set_boolean(GROUP, "Hidden", !s.is_active());
            let r = std::fs::create_dir_all(target.parent().expect("has parent")).map_err(|e| e.to_string()).and_then(|_| key.save_to_file(&target).map_err(|e| e.to_string()));
            if let Err(e) = r { alert(window_of(s).as_ref(), "Startup not changed", &e); }
        });
        list.append(&row(&name, &path.to_string_lossy(), &sw));
    }
    if list.first_child().is_none() { list.append(&label("Nothing opens at login", &["muted"])); }
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_package_owners() {
        let o = super::owners("vlc: /usr/share/applications/vlc.desktop\ndiversion by x from: /a\nlibfoo:amd64, bar: /usr/b.desktop\n");
        let of = |f: &str| o.get(std::path::Path::new(f)).map(String::as_str);
        assert_eq!((of("/usr/share/applications/vlc.desktop"), of("/usr/b.desktop"), o.len()), (Some("vlc"), Some("libfoo"), 2));
    }

    #[test]
    fn finds_windows_programs() {
        let list = "7-Zip|||7-Zip 24.09\r\n{AB-1}|||Notepad++ (64-bit x64)\r\n";
        let find = |a: &str, b: &str| super::windows_entry(list, &[a.into(), b.into()]);
        assert_eq!(find("7-Zip File Manager", "7-Zip").as_deref(), Some("7-Zip"));
        assert_eq!(find("Notepad++", "").as_deref(), Some("{AB-1}"));
        assert_eq!(find("Other", ""), None);
    }
    #[test]
    fn unquotes_program() { assert_eq!(super::program("\"/home/a b/100%% x.AppImage\" %U").unwrap().to_str().unwrap(), "/home/a b/100% x.AppImage"); }
}
