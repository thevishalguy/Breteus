//! Shut down, restart, sleep, hibernate, switch user or log out. Alt+F4 opens it when no window is in use.
use crate::{Overlay, Shell, overlay};
use breteus_ui::{gtk, gtk::{gio, glib, prelude::*}, *};
use std::rc::Rc;

pub struct Power { pub overlay: Overlay, tiles: Vec<(&'static str, gtk::Button)>, note: gtk::Label }

const TILES: [(&str, &str, &str); 6] = [("poweroff", "power_settings_new", "Shut down"), ("reboot", "restart_alt", "Restart"), ("suspend", "bedtime", "Sleep"),
    ("hibernate", "ac_unit", "Hibernate"), ("switch", "manage_accounts", "Switch user"), ("logout", "logout", "Log out")];

/// What logind says about sleeping and hibernating here.
fn able(method: &str) -> bool {
    breteus_ui::run(&["busctl", "call", "org.freedesktop.login1", "/org/freedesktop/login1", "org.freedesktop.login1.Manager", method]).is_ok_and(|a| a.contains("\"yes\"") || a.contains("\"challenge\""))
}

fn why_not(live: bool, states: &str, lockdown: &str) -> &'static str {
    if live { "Hibernate needs Breteus installed on a disk, as it saves the memory there." }
    else if !lockdown.contains("[none]") && !lockdown.is_empty() { "Secure Boot is on, and Linux does not hibernate with it. Use Sleep, or turn Secure Boot off in the firmware settings." }
    else if !states.contains("disk") { "This computer cannot hibernate." }
    else { "Hibernate needs a swap file as large as the memory. The installer makes one when the disk has room." }
}

fn accounts() -> usize {
    std::fs::read_to_string("/etc/passwd").unwrap_or_default().lines().map(|l| l.split(':').collect::<Vec<_>>())
        .filter(|f| f.len() == 7 && f[2].parse().is_ok_and(|id: u32| (1000..60000).contains(&id)) && !f[6].ends_with("nologin") && !f[6].ends_with("false")).count()
}

fn switch_user() {
    if accounts() < 2 {
        dialog(None, "Power", "You are the only user", "Add a second account first. Then both of you can stay logged in and switch here.", None, &[("Cancel", ""), ("Add a user", "suggested")],
            |i| if i == Some(1) { launch(&["breteus-settings", "--page", "users"]) });
        return;
    }
    // This session stays behind the lock screen, which needs a moment to cover it.
    launch(&["breteus-greeter", "--lock"]);
    glib::timeout_add_local_once(std::time::Duration::from_millis(1200), || daemon(breteus_ipc::Request::SwitchUser, |_| {}, |r| if let Err(e) = r { eprintln!("switch user: {e}") }));
}

impl Power {
    pub fn new(app: &gtk::Application) -> Rc<Self> {
        let row = hbox!(12;);
        row.set_homogeneous(true);
        let tiles: Vec<_> = TILES.map(|(id, image, text)| {
            let caption = label(text, &["body-sm"]);
            caption.set_xalign(0.5);
            let b = gtk::Button::builder().child(&vbox!(12; icon(image, 32), caption)).css_classes(["card", "power"]).build();
            b.update_property(&[gtk::accessible::Property::Label(text)]);
            row.append(&b);
            (id, b)
        }).into();
        let note = wrapped("", &["body-sm", "muted"]);
        note.set_max_width_chars(80);
        let panel = vbox!(16; label("What should the computer do?", &["title"]), row, note);
        panel.set_css_classes(&["panel", "low", "auth", "reveal"]);
        panel.set_vexpand(true);
        let overlay = overlay(app, "breteus-power", &panel, gtk::Align::Center);
        on_config(glib::clone!(#[weak] panel, move |_| panel.set_valign(gtk::Align::Center)));
        for (id, b) in &tiles {
            let id = *id;
            b.connect_clicked(glib::clone!(#[weak(rename_to = w)] overlay.window, move |_| {
                w.set_visible(false);
                match id { "switch" => switch_user(), "logout" => launch(&["labwc", "--exit"]), verb => launch(&["systemctl", verb]) }
            }));
        }
        Rc::new(Self { overlay, tiles, note })
    }

    pub fn open(&self, shell: &Shell) {
        let open = shell.windows.borrow().len();
        let warning = match open { 0 => String::new(), 1 => "Shutting down, restarting or logging out closes the open app. Save your work first.".into(), n => format!("Shutting down, restarting or logging out closes {n} open windows. Save your work first.") };
        self.note.set_text(&warning);
        self.note.set_visible(!warning.is_empty());
        self.overlay.window.present();
        self.tiles[0].1.grab_focus();
        let tile = |id: &str| self.tiles.iter().find(|t| t.0 == id).expect("listed above").1.clone();
        background(|| (able("CanSuspend"), able("CanHibernate")), glib::clone!(#[weak(rename_to = note)] self.note, #[strong(rename_to = sleep)] tile("suspend"), #[strong(rename_to = hibernate)] tile("hibernate"), move |(can_sleep, can_hibernate)| {
            sleep.set_sensitive(can_sleep);
            hibernate.set_sensitive(can_hibernate);
            if can_hibernate { return; }
            let read = |p: &str| std::fs::read_to_string(p).unwrap_or_default();
            let reason = why_not(std::path::Path::new("/run/live/medium").exists(), &read("/sys/power/state"), &read("/sys/kernel/security/lockdown"));
            note.set_text(&if note.text().is_empty() { reason.to_string() } else { format!("{}\n{reason}", note.text()) });
            note.set_visible(true);
        }));
    }
}

pub fn action(shell: &Rc<Shell>, app: &gtk::Application) {
    let a = gio::SimpleAction::new("power", None);
    a.connect_activate(glib::clone!(#[strong] shell, move |_, _| shell.toggle("power")));
    app.add_action(&a);
}

#[cfg(test)]
mod tests {
    #[test]
    fn explains_why_not() {
        assert!(super::why_not(true, "", "").contains("installed"));
        assert!(super::why_not(false, "freeze mem", "none [integrity] confidentiality").contains("Secure Boot"));
        assert!(super::why_not(false, "freeze mem", "[none] integrity confidentiality").contains("cannot"));
        assert!(super::why_not(false, "freeze mem disk", "[none] integrity confidentiality").contains("swap"));
    }
}
