//! VPN: WireGuard connections, kept and run by NetworkManager.
use breteus_ui::{gtk, gtk::{gio, glib, prelude::*}, *};
use std::{io::Write, os::unix::fs::OpenOptionsExt, rc::Rc};

fn main() -> glib::ExitCode {
    let app = application("org.breteus.Vpn", gio::ApplicationFlags::FLAGS_NONE);
    quit_shortcut(&app);
    app.connect_activate(|app| match app.windows().first() { Some(w) => w.present(), None => window(app) });
    app.run()
}

/// The parts of a WireGuard file that show whether it can work: the server's address, or what is missing.
fn check(text: &str) -> Result<String, String> {
    let value = |section: &str, key: &str| {
        let mut now = String::new();
        text.lines().map(|l| l.split('#').next().unwrap_or_default().trim()).find_map(|l| {
            if l.starts_with('[') { now = l.trim_matches(['[', ']']).to_lowercase(); }
            let (k, v) = l.split_once('=')?;
            (now == section && k.trim().eq_ignore_ascii_case(key) && !v.trim().is_empty()).then(|| v.trim().to_string())
        })
    };
    // A key is 32 bytes in base64.
    let key = |section: &str, name: &str| value(section, name).filter(|k| k.len() == 44 && k.ends_with('=')).ok_or(format!("{name} is missing or damaged"));
    key("interface", "PrivateKey")?;
    key("peer", "PublicKey")?;
    value("interface", "Address").ok_or("Address is missing")?;
    value("peer", "AllowedIPs").ok_or("AllowedIPs is missing")?;
    value("peer", "Endpoint").ok_or("Endpoint, the address of the server, is missing".into())
}

/// NetworkManager names the network device after the file, and Linux allows 15 letters for that.
fn device(name: &str) -> String {
    let n: String = name.chars().filter(|c| c.is_ascii_alphanumeric() || "-_".contains(*c)).take(15).collect();
    if n.is_empty() { "vpn".into() } else { n }
}

fn import(name: &str, text: &str) -> Result<(), String> {
    let server = check(text)?;
    let dir = glib::user_runtime_dir().join("breteus-vpn");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let taken = run(&["nmcli", "-g", "NAME", "connection", "show"]).unwrap_or_default();
    let name = device(name);
    let name = (1..).map(|i| if i == 1 { name.clone() } else { format!("{}{i}", name.chars().take(13).collect::<String>()) }).find(|n| !taken.lines().any(|t| t.split(" (").next() == Some(n))).expect("some number is free");
    let file = dir.join(format!("{name}.conf"));
    // It holds the private key, so nobody else may read it.
    let result = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&file).and_then(|mut f| f.write_all(text.as_bytes())).map_err(|e| e.to_string())
        .and_then(|_| run(&["nmcli", "connection", "import", "type", "wireguard", "file", &file.to_string_lossy()]));
    let _ = std::fs::remove_file(&file);
    result?;
    // Importing also connects, and would again at every start; that is the user's choice.
    // nmcli does not tell the server later, so the name carries it.
    let shown = format!("{name} ({server})");
    run(&["nmcli", "connection", "modify", "id", &name, "connection.autoconnect", "no", "connection.id", &shown])?;
    let _ = run(&["nmcli", "connection", "down", "id", &shown]);
    Ok(())
}

struct Vpn { name: String, on: bool, traffic: Option<(u64, u64)> }
fn list() -> Vec<Vpn> {
    run(&["nmcli", "-t", "-e", "no", "-f", "TYPE,DEVICE,NAME", "connection", "show"]).unwrap_or_default().lines().filter_map(|l| {
        let mut f = l.splitn(3, ':');
        if f.next()? != "wireguard" { return None; }
        let (dev, name) = (f.next()?.to_string(), f.next()?.to_string());
        let bytes = |what: &str| std::fs::read_to_string(format!("/sys/class/net/{dev}/statistics/{what}_bytes")).ok()?.trim().parse().ok();
        Some(Vpn { name, on: !dev.is_empty(), traffic: bytes("rx").zip(bytes("tx")) })
    }).collect()
}

fn window(app: &gtk::Application) {
    let win = gtk::ApplicationWindow::builder().application(app).title("VPN").default_width(600).default_height(480).build();
    let shield = icon("shield_lock", 40);
    let state = label("", &["headline-md"]);
    let detail = wrapped("", &["muted"]);
    let rows = vbox!(4;);
    let (open, paste) = (button("Add from a file…", &["suggested"]), button("Paste a configuration…", &[]));
    let content = vbox!(16; hbox!(16; shield, vbox!(4; state, detail)), rows, hbox!(8; open, paste),
        wrapped("A VPN needs a server. You get its WireGuard configuration, a small .conf file, from a VPN provider's website, from your company, or from your own server.", &["body-sm", "muted"]));
    content.add_css_class("auth");
    win.set_child(Some(&scrolled(&content)));

    type Reload = Rc<dyn Fn()>;
    let slot: Rc<std::cell::RefCell<Option<Reload>>> = Rc::default();
    let reload: Reload = Rc::new(glib::clone!(#[weak] rows, #[weak] state, #[weak] detail, #[weak] shield, #[strong] slot, move || background(list, glib::clone!(#[weak] rows, #[weak] state, #[weak] detail, #[weak] shield, #[strong] slot, move |all: Vec<Vpn>| {
        let Some(again) = slot.borrow().clone() else { return };
        let on = all.iter().find(|v| v.on);
        shield.set_css_classes(&[if on.is_some() { "success-text" } else { "muted" }]);
        state.set_text(if on.is_some() { "Connected" } else { "Not connected" });
        detail.set_text(&on.map_or("Your traffic goes directly to the internet.".into(), |v| format!("Through {}{}", v.name, v.traffic.map_or(String::new(), |(down, up)| format!(" · {} received, {} sent", bytes(down), bytes(up))))));
        clear_box(&rows);
        for v in all {
            let act = |text: &str, class: &str, argv: [&str; 5]| {
                let (b, argv, again) = (button(text, &[class]), argv.map(String::from), again.clone());
                b.connect_clicked(move |b| {
                    b.set_sensitive(false);
                    let (argv, again, b) = (argv.clone(), again.clone(), b.clone());
                    background(move || run(&argv.each_ref().map(String::as_str)), move |r| { b.set_sensitive(true); if let Err(e) = r { alert(window_of(&b).as_ref(), "That did not work", &e); } again(); });
                });
                b
            };
            let remove = act("Remove", "destructive", ["nmcli", "connection", "delete", "id", &v.name]);
            let switch = if v.on { act("Disconnect", "plain", ["nmcli", "connection", "down", "id", &v.name]) } else { act("Connect", "suggested", ["nmcli", "connection", "up", "id", &v.name]) };
            rows.append(&row(&v.name, if v.on { "Connected" } else { "" }, &hbox!(8; remove, switch)));
        }
    }))));
    slot.replace(Some(reload.clone()));
    let add = Rc::new(glib::clone!(#[weak] win, #[strong] reload, move |name: String, text: String| {
        let reload = reload.clone();
        background(move || import(&name, &text), move |r| { if let Err(e) = r { alert(Some(win.upcast_ref()), "This configuration cannot be used", &e); } reload(); });
    }));
    open.connect_clicked(glib::clone!(#[weak] win, #[strong] add, move |_| {
        let add = add.clone();
        gtk::FileDialog::builder().title("WireGuard configuration").build().open(Some(&win), gio::Cancellable::NONE, glib::clone!(#[weak] win, move |r| if let Some(p) = r.ok().and_then(|f| f.path()) {
            match std::fs::read_to_string(&p) { Ok(t) => add(p.file_stem().unwrap_or_default().to_string_lossy().into_owned(), t), Err(e) => alert(Some(win.upcast_ref()), "The file cannot be read", &e.to_string()) }
        }));
    }));
    paste.connect_clicked(glib::clone!(#[weak] win, #[strong] add, move |_| {
        let view = gtk::TextView::builder().css_classes(["input"]).build();
        let sc = scrolled(&view);
        sc.set_size_request(-1, 200);
        let (add, read) = (add.clone(), view.clone());
        dialog(Some(win.upcast_ref()), "VPN", "Paste a WireGuard configuration", "It starts with [Interface].", Some(sc.upcast_ref()), &[("Cancel", ""), ("Add", "suggested")], move |i| if i == Some(1) { let b = read.buffer(); add("vpn".into(), b.text(&b.start_iter(), &b.end_iter(), false).into()); });
        view.grab_focus();
    }));
    let changes = gio::NetworkMonitor::default().connect_network_changed(glib::clone!(#[strong] reload, move |_, _| reload()));
    let changes = std::cell::Cell::new(Some(changes));
    win.connect_destroy(move |_| { slot.take(); if let Some(id) = changes.take() { gio::NetworkMonitor::default().disconnect(id); } });
    // The traffic figures.
    glib::timeout_add_seconds_local(5, glib::clone!(#[weak] win, #[strong] reload, #[upgrade_or] glib::ControlFlow::Break, move || { if win.is_active() { reload(); } glib::ControlFlow::Continue }));
    reload();
    win.present();
}

#[cfg(test)]
mod tests {
    use super::*;
    const KEY: &str = "yAnz5TF+lXXJte14tji3zlMNq+hd2rYUIgJBgB3fBmk=";

    #[test]
    fn configurations() {
        let good = format!("[Interface]\nPrivateKey = {KEY}\nAddress = 10.0.0.2/32 # mine\nDNS = 1.1.1.1\n\n[Peer]\nPublicKey={KEY}\nAllowedIPs = 0.0.0.0/0\nendpoint = vpn.example.com:51820\n");
        assert_eq!(check(&good).unwrap(), "vpn.example.com:51820");
        assert!(check(&good.replace("endpoint", "#endpoint")).unwrap_err().contains("Endpoint"));
        assert!(check(&good.replacen(KEY, "short", 1)).unwrap_err().contains("PrivateKey"));
        assert!(check("hello").is_err());
        assert_eq!((device("My VPN (Home) number 12345").as_str(), device("…").as_str()), ("MyVPNHomenumber", "vpn"));
    }
}
