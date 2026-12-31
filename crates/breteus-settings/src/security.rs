//! Password, lock, firewall, updates, per-app permissions and accounts.
use crate::{choice, command_switch, heading, live_switch, save};
use breteus_ipc::{Request, call, check_password, valid_username};
use breteus_ui::{gtk, gtk::{glib, prelude::*}, *};

fn args(a: &[&str]) -> Vec<String> { a.iter().map(|s| s.to_string()).collect() }
fn secret() -> gtk::PasswordEntry { gtk::PasswordEntry::builder().show_peek_icon(true).activates_default(true).build() }
fn field(text: &str, w: &impl IsA<gtk::Widget>) -> gtk::Box { w.upcast_ref::<gtk::Widget>().update_property(&[gtk::accessible::Property::Label(text)]); let b = vbox!(4; label(text, &["label", "muted"])); b.append(w); b }

fn daemon_switch(get: Request, set: fn(bool) -> Request) -> gtk::Switch {
    let get = std::sync::Arc::new(get);
    live_switch(move || call(&get, |_| {}).and_then(|f| f.ok_or("The service gave no answer".into())), move |on, done| daemon(set(on), |_| {}, move |r| done(r.map(drop))))
}

pub fn page() -> gtk::Widget {
    let c = config();
    let password = button("Change…", &[]);
    password.connect_clicked(change_password);
    let times = [("1 minute", 1), ("5 minutes", 5), ("10 minutes", 10), ("15 minutes", 15), ("30 minutes", 30), ("1 hour", 60), ("Never", 0)];
    let lock = choice(&times, times.iter().position(|t| t.1 == c.session.lock_after_minutes).unwrap_or(2), |w, v| save(w, |c| c.session.lock_after_minutes = v));
    let firewall = button("Open", &[]);
    firewall.connect_clicked(|b| { let _ = b.activate_action("win.page", Some(&"firewall".to_variant())); });
    let updates = daemon_switch(Request::AutoUpdates, |enabled| Request::SetAutoUpdates { enabled });
    let armor = label("…", &["mono"]);
    background(apparmor, glib::clone!(#[weak] armor, move |t: String| armor.set_text(&t)));
    vbox!(8; heading("Sign-in"), row("Password", "Used to log in, unlock and approve changes", &password), row("Lock when idle for", "", &lock),
        heading("Protection"), row("Firewall", "Rules, programs that wait for connections, and what was blocked", &firewall), row("AppArmor", "Limits what system services and some apps can reach", &armor),
        row("Automatic security updates", "Installed in the background. The computer is never restarted for you.", &updates)).upcast()
}

fn apparmor() -> String {
    if std::fs::read_to_string("/sys/module/apparmor/parameters/enabled").map_or(true, |s| s.trim() != "Y") { return "Off".into(); }
    // The kernel lists loaded profiles as directories that every user may count.
    let profiles = std::fs::read_dir("/sys/kernel/security/apparmor/policy/profiles").map_or(0, |d| d.count());
    if profiles == 0 { "On · no profiles loaded".into() } else { format!("On · {profiles} profiles loaded") }
}

fn change_password(near: &gtk::Button) {
    let (old, new, again) = (secret(), secret(), secret());
    let form = vbox!(8; field("Current password", &old), field("New password", &new), field("Repeat new password", &again));
    let near = near.clone();
    let focus = old.clone();
    dialog(window_of(&near).as_ref(), "Password", "Change your password", "", Some(form.upcast_ref()), &[("Cancel", ""), ("Change", "suggested")], move |i| if i == Some(1) {
        let w = window_of(&near);
        let text = new.text().to_string();
        if let Err(e) = check_password(&text) { return alert(w.as_ref(), "Password not changed", e); }
        if text != again.text() { return alert(w.as_ref(), "Password not changed", "The two new passwords are different."); }
        daemon(Request::ChangePassword { old: old.text().into(), new: text }, |_| {}, move |r| match r { Ok(_) => alert(w.as_ref(), "Password changed", ""), Err(e) => alert(w.as_ref(), "Password not changed", &e) });
    });
    focus.grab_focus();
}

// ---- App permissions ----

/// One switch: its effective state, and the command that grants or removes it.
struct Permission { title: &'static str, note: &'static str, on: bool, grant: Vec<String>, deny: Vec<String> }

/// `context` is `flatpak info --show-permissions`, which already includes overrides; `portal` is `flatpak permission-show`.
fn permissions_of(app: &str, context: &str, portal: &str) -> Vec<Permission> {
    let has = |key: &str, any: &[&str]| context.lines().filter_map(|l| l.split_once('=')).filter(|l| l.0 == key).flat_map(|l| l.1.split(';')).any(|v| any.contains(&v.split(':').next().unwrap_or(v)));
    let asks = |table: &str, object: &str| !portal.lines().map(|l| l.split_whitespace().collect::<Vec<_>>())
        .any(|f| f.first() == Some(&table) && f.get(1) == Some(&object) && f.get(3).is_some_and(|p| p.starts_with("no") || p.starts_with("NONE")));
    let over = |flag: &str| args(&["flatpak", "override", "--user", flag, app]);
    let store = |table: &str, object: &str, v: &[&str]| { let mut a = args(&["flatpak", "permission-set", table, object, app]); a.extend(args(v)); a };
    let two = |a: &str, b: &str| args(&["flatpak", "override", "--user", a, b, app]);
    vec![
        Permission { title: "Camera", note: "Through the system prompt", on: asks("devices", "camera"), grant: store("devices", "camera", &["yes"]), deny: store("devices", "camera", &["no"]) },
        Permission { title: "Microphone and sound", note: "Flatpak controls both together", on: has("sockets", &["pulseaudio"]), grant: over("--socket=pulseaudio"), deny: over("--nosocket=pulseaudio") },
        Permission { title: "Location", note: "", on: asks("location", "location"), grant: store("location", "location", &["EXACT", "0"]), deny: store("location", "location", &["NONE", "0"]) },
        Permission { title: "All personal files", note: "Files you pick in a dialog are always available", on: has("filesystems", &["host", "home"]), grant: over("--filesystem=home"), deny: two("--nofilesystem=home", "--nofilesystem=host") },
        Permission { title: "All devices and USB", note: "Raw access, including cameras and controllers", on: has("devices", &["all"]), grant: over("--device=all"), deny: over("--nodevice=all") },
        Permission { title: "Network", note: "", on: has("shared", &["network"]), grant: over("--share=network"), deny: over("--unshare=network") },
        Permission { title: "Notifications", note: "", on: asks("notifications", "notification"), grant: store("notifications", "notification", &["yes"]), deny: store("notifications", "notification", &["no"]) },
        Permission { title: "Run in background", note: "", on: asks("background", "background"), grant: store("background", "background", &["yes"]), deny: store("background", "background", &["no"]) },
    ]
}
fn read_permissions(app: &str) -> Result<Vec<Permission>, String> {
    Ok(permissions_of(app, &run(&["flatpak", "info", "--show-permissions", app])?, &run(&["flatpak", "permission-show", app]).unwrap_or_default()))
}

pub fn permissions() -> gtk::Widget {
    let list = vbox!(8;);
    background(|| run(&["flatpak", "list", "--app", "--columns=application,name"]), glib::clone!(#[weak] list, move |r: Result<String, String>| {
        let text = match r { Ok(t) => t, Err(e) => return list.append(&wrapped(&e, &["error-text"])) };
        for (id, name) in text.lines().filter_map(|l| l.split_once('\t')) {
            let rows = vbox!(4;);
            let open = gtk::Expander::builder().label(name).child(&rows).build();
            let id = id.to_string();
            open.connect_expanded_notify(move |_| if rows.first_child().is_none() {
                for (i, p) in read_permissions(&id).unwrap_or_default().into_iter().enumerate() {
                    let id = id.clone();
                    let sw = command_switch(move || read_permissions(&id).map(|v| v[i].on), move |on| if on { p.grant.clone() } else { p.deny.clone() });
                    rows.append(&row(p.title, p.note, &sw));
                }
                let reset = button("Reset to the app's defaults", &[]);
                rows.append(&reset);
                let (id, rows) = (id.clone(), rows.clone());
                reset.connect_clicked(move |b| {
                    let r = run(&["flatpak", "override", "--user", "--reset", &id]).and_then(|_| run(&["flatpak", "permission-reset", &id]));
                    if let Err(e) = r { alert(window_of(b).as_ref(), "Could not reset", &e); }
                    clear_box(&rows);
                    if let Some(x) = rows.parent().and_downcast::<gtk::Expander>() { x.set_expanded(false); }
                });
            });
            list.append(&open);
        }
        if list.first_child().is_none() { list.append(&label("No Flatpak apps are installed", &["muted"])); }
    }));
    vbox!(8; heading("Sandboxed apps"), wrapped("Changes apply the next time the app starts.", &["body-sm", "muted"]), list,
        heading("Other apps"), wrapped("Apps from .deb packages and AppImages, including Google Chrome, run with your account's access. Chrome asks per website; manage that in Chrome under Privacy and security.", &["body-sm", "muted"])).upcast()
}

// ---- Users ----

/// (login, full name, administrator) of the people on this computer.
fn people(passwd: &str, group: &str) -> Vec<(String, String, bool)> {
    let admins: Vec<&str> = group.lines().filter(|l| l.starts_with("sudo:")).flat_map(|l| l.rsplit(':').next().unwrap_or_default().split(',')).collect();
    passwd.lines().map(|l| l.split(':').collect::<Vec<_>>()).filter(|f| f.len() >= 7 && f[2].parse::<u32>().is_ok_and(|u| (1000..60000).contains(&u)))
        .map(|f| (f[0].into(), f[4].split(',').next().unwrap_or_default().into(), admins.contains(&f[0]))).collect()
}

pub fn users() -> gtk::Widget {
    let list = vbox!(8;);
    fill_users(&list);
    let add = button("Add user…", &["suggested"]);
    add.connect_clicked(glib::clone!(#[weak] list, move |b| {
        let (name, pass, again) = (gtk::Entry::new(), secret(), secret());
        let admin = gtk::CheckButton::with_label("Administrator");
        let form = vbox!(8; field("User name", &name), field("Password", &pass), field("Repeat password", &again), admin);
        let (b, focus) = (b.clone(), name.clone());
        dialog(window_of(&b).as_ref(), "Users", "Add a user", "", Some(form.upcast_ref()), &[("Cancel", ""), ("Add", "suggested")], move |i| if i == Some(1) {
            let w = window_of(&b);
            let (n, p) = (name.text().to_string(), pass.text().to_string());
            if !valid_username(&n) { return alert(w.as_ref(), "User not added", "Start with a lowercase letter; use lowercase letters, digits, - and _."); }
            if let Err(e) = check_password(&p) { return alert(w.as_ref(), "User not added", e); }
            if p != again.text() { return alert(w.as_ref(), "User not added", "The two passwords are different."); }
            daemon(Request::AddUser { name: n, password: p, admin: admin.is_active() }, |_| {}, glib::clone!(#[weak] list, move |r| match r { Ok(_) => fill_users(&list), Err(e) => alert(w.as_ref(), "User not added", &e) }));
        });
        focus.grab_focus();
    }));
    vbox!(8; hbox!(8; expand(heading("People on this computer")), add), list).upcast()
}
fn fill_users(list: &gtk::Box) {
    clear_box(list);
    let read = |p| std::fs::read_to_string(p).unwrap_or_default();
    for (name, full, admin) in people(&read("/etc/passwd"), &read("/etc/group")) {
        let role = label(if admin { "Administrator" } else { "Standard" }, &["mono", "muted"]);
        list.append(&hbox!(12; avatar(&name, true), expand(row(if full.is_empty() { &name } else { &full }, &name, &role))));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flatpak_permissions() {
        let on = |ctx: &str, portal: &str| permissions_of("a.b", ctx, portal).iter().filter(|p| p.on).map(|p| p.title).collect::<Vec<_>>();
        let ctx = "[Context]\nshared=network;ipc;\nsockets=x11;\ndevices=dri;\nfilesystems=home:ro;xdg-download;\n";
        let got = on(ctx, "devices camera a.b no 0x00\nnotifications notification a.b yes 0x00");
        assert!(got.contains(&"Network") && got.contains(&"All personal files") && got.contains(&"Notifications"));
        assert!(!got.contains(&"Camera") && !got.contains(&"All devices and USB") && !got.contains(&"Microphone and sound"));
    }

    #[test]
    fn lists_people() {
        let p = people("root:x:0:0::/root:/bin/sh\nann:x:1000:1000:Ann B,,,:/home/ann:/bin/bash\nnobody:x:65534:1::/:/x", "adm:x:4:x\nsudo:x:27:ann,bob");
        assert_eq!(p, [("ann".to_string(), "Ann B".to_string(), true)]);
    }
}
