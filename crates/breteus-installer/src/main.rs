//! Install Breteus to a disk. The erase itself runs in the root daemon after a password prompt.
use breteus_ipc::{InstallPlan, Request, check_password, valid_username};
use breteus_ui::{gtk, gtk::{gio, glib, prelude::*}, *};
use std::rc::Rc;

struct Disk { path: String, text: String }

fn main() -> glib::ExitCode {
    let app = application("org.breteus.Installer", gio::ApplicationFlags::FLAGS_NONE);
    app.connect_activate(|app| match app.windows().first() { Some(w) => w.present(), None => window(app) });
    app.run()
}

/// Writable whole disks of at least 16 GB, leaving out the one Breteus is running from.
fn disks() -> Vec<Disk> {
    let live = breteus_ui::run(&["findmnt", "-n", "-o", "SOURCE", "/run/live/medium"]).unwrap_or_default().trim().to_string();
    let json = breteus_ui::run(&["lsblk", "-J", "-b", "-p", "-o", "NAME,TYPE,SIZE,MODEL,RO,MOUNTPOINTS"]).unwrap_or_default();
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&json) else { return Vec::new() };
    v["blockdevices"].as_array().into_iter().flatten().filter_map(|d| {
        let (path, size) = (d["name"].as_str()?, d["size"].as_u64()?);
        let holds_live = !live.is_empty() && live.starts_with(path);
        (d["type"] == "disk" && d["ro"] == false && size >= 16_000_000_000 && !holds_live && !path.starts_with("/dev/zram"))
            .then(|| Disk { path: path.into(), text: format!("{} — {} ({path})", d["model"].as_str().unwrap_or("Disk").trim(), bytes(size)) })
    }).collect()
}

fn window(app: &gtk::Application) {
    let win = gtk::ApplicationWindow::builder().application(app).title("Install Breteus").default_width(640).default_height(620).build();
    let list = Rc::new(disks());
    let names: Vec<&str> = list.iter().map(|d| d.text.as_str()).collect();
    let disk = gtk::DropDown::from_strings(&names);
    let entry = |hint: &str, text: &str| gtk::Entry::builder().placeholder_text(hint).text(text).width_chars(28).build();
    let secret = |hint: &str| gtk::PasswordEntry::builder().placeholder_text(hint).show_peek_icon(true).width_request(260).build();
    let (user, host, pass, again) = (entry("alex", ""), entry("breteus", "breteus"), secret("At least 8 characters"), secret("Repeat it"));
    let problem = wrapped("", &["error-text"]);
    let go = button("Erase disk and install", &["suggested"]);
    go.set_halign(gtk::Align::End);

    let form = vbox!(12; label("Install Breteus", &["headline"]),
        wrapped("The whole disk is erased, including any other system on it. Installing beside another system is not supported.", &["muted"]),
        row("Disk", "Everything on it will be deleted", &disk), row("User name", "Lowercase letters, digits, - and _", &user), row("Computer name", "", &host),
        row("Password", "", &pass), row("Repeat password", "", &again), problem, go);
    form.add_css_class("auth");
    let stack = gtk::Stack::new();
    stack.add_named(&scrolled(&form), Some("form"));
    let bar = gtk::ProgressBar::builder().show_text(false).build();
    let step = label("Starting…", &["title"]);
    let detail = ellipsized("", &["mono", "muted"]);
    let work = vbox!(16; step, bar, detail, wrapped("Keep the computer on until this finishes.", &["muted"]));
    work.add_css_class("auth");
    work.set_valign(gtk::Align::Center);
    stack.add_named(&work, Some("work"));
    win.set_child(Some(&stack));
    if list.is_empty() { problem.set_text("No disk of 16 GB or more was found."); go.set_sensitive(false); }

    go.connect_clicked(glib::clone!(#[weak] win, move |_| {
        let Some(target) = list.get(disk.selected() as usize) else { return };
        let plan = InstallPlan { disk: target.path.clone(), hostname: host.text().into(), username: user.text().into(), password: pass.text().into() };
        let error = if !valid_username(&plan.username) || plan.username == "root" { "Choose a user name of lowercase letters, digits, - and _." }
            else if let Err(e) = check_password(&plan.password) { e } else if plan.password != again.text() { "The two passwords differ." } else { "" };
        problem.set_text(error);
        if !error.is_empty() { return; }
        let plan = std::cell::RefCell::new(Some(plan));
        let (win2, stack, bar, step, detail, problem) = (win.clone(), stack.clone(), bar.clone(), step.clone(), detail.clone(), problem.clone());
        confirm(Some(win.upcast_ref()), &format!("Erase {}?", target.text), "All files on this disk will be permanently deleted. This cannot be undone.", "Erase and Install", move || {
            let Some(plan) = plan.take() else { return };
            stack.set_visible_child_name("work");
            win2.set_deletable(false);
            let (bar, step, detail) = (bar.clone(), step.clone(), detail.clone());
            let (win, stack, problem) = (win2.clone(), stack.clone(), problem.clone());
            daemon(Request::InstallToDisk(plan), move |line| {
                // The script prints "@PERCENT message" for each stage.
                match line.strip_prefix('@').and_then(|l| l.split_once(' ')).and_then(|(p, m)| Some((p.parse::<f64>().ok()?, m))) {
                    Some((p, m)) => { bar.set_fraction(p / 100.0); step.set_text(m); }
                    None => detail.set_text(&line),
                }
            }, move |r| {
                win.set_deletable(true);
                match r {
                    Ok(_) => { dialog(Some(win.upcast_ref()), "Breteus", "Breteus is installed", "Remove the installation medium when the computer restarts.", None, &[("Later", ""), ("Restart now", "suggested")], |i| if i == Some(1) { launch(&["systemctl", "reboot"]) }); }
                    Err(e) => { stack.set_visible_child_name("form"); problem.set_text(&format!("Installation failed: {e}")); }
                }
            });
        });
    }));
    win.present();
}
