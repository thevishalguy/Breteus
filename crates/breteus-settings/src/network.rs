//! Wi-Fi, Ethernet, DNS and Bluetooth, through NetworkManager and BlueZ.
use crate::{command_switch, heading};
use breteus_ui::{gtk, gtk::{gio, glib, prelude::*}, *};
use std::rc::Rc;

type Reload = Rc<dyn Fn()>;

/// Split one line of `nmcli -t`, where `\:` is a literal colon.
fn fields(line: &str) -> Vec<String> {
    let (mut out, mut esc) = (vec![String::new()], false);
    for c in line.chars() {
        let last = out.last_mut().expect("never empty");
        if esc { last.push(c); esc = false; } else if c == '\\' { esc = true; } else if c == ':' { out.push(String::new()); } else { last.push(c); }
    }
    out
}

fn act(near: &impl IsA<gtk::Widget>, argv: Vec<String>, reload: &Reload) {
    let (w, reload) = (window_of(near), reload.clone());
    near.set_sensitive(false);
    let near = near.clone().upcast::<gtk::Widget>();
    background(move || run(&argv.iter().map(String::as_str).collect::<Vec<_>>()), move |r| { near.set_sensitive(true); if let Err(e) = r { alert(w.as_ref(), "The network was not changed", &e); } reload(); });
}
fn args(a: &[&str]) -> Vec<String> { a.iter().map(|s| s.to_string()).collect() }

pub fn page() -> gtk::Widget {
    let radio = command_switch(|| run(&["nmcli", "radio", "wifi"]).map(|o| o.trim() == "enabled"), |on| args(&["nmcli", "radio", "wifi", if on { "on" } else { "off" }]));
    let (nets, wired) = (vbox!(4;), vbox!(4;));
    let scan = button("Scan", &[]);
    let hidden = button("Hidden network…", &[]);
    let slot: Rc<std::cell::RefCell<Option<Reload>>> = Rc::default();
    let reload: Reload = Rc::new(glib::clone!(#[weak] nets, #[weak] wired, #[strong] slot, move || {
        let Some(again) = slot.borrow().clone() else { return };
        background(|| (run(&["nmcli", "-t", "-f", "IN-USE,SSID,SIGNAL,SECURITY", "device", "wifi", "list"]), run(&["nmcli", "-t", "-f", "NAME,TYPE", "connection", "show"]).unwrap_or_default(),
            run(&["nmcli", "-t", "-f", "DEVICE,TYPE,STATE,CONNECTION", "device"]).unwrap_or_default()), glib::clone!(#[weak] nets, #[weak] wired, move |(wifi, saved, devices): (Result<String, String>, String, String)| {
            clear_box(&nets);
            clear_box(&wired);
            let saved: Vec<String> = saved.lines().map(fields).filter(|f| f.get(1).is_some_and(|t| t.contains("wireless"))).map(|f| f[0].clone()).collect();
            let mut seen = Vec::new();
            for f in wifi.unwrap_or_default().lines().map(fields).filter(|f| f.len() >= 4 && !f[1].is_empty()) {
                if seen.contains(&f[1]) { continue; }
                seen.push(f[1].clone());
                nets.append(&wifi_row(&f, saved.contains(&f[1]), &again));
            }
            if seen.is_empty() { nets.append(&label("No Wi-Fi networks found", &["muted"])); }
            for f in devices.lines().map(fields).filter(|f| f.len() >= 4 && ["ethernet", "wifi"].contains(&f[1].as_str())) {
                let more = button("Details", &[]);
                more.set_sensitive(f[2] == "connected");
                let (dev, con) = (f[0].clone(), f[3].clone());
                more.connect_clicked(glib::clone!(#[strong] again, move |b| details(b, &dev, &con, &again)));
                wired.append(&row(&f[0], &format!("{} · {}", f[1], f[2]), &more));
            }
        }));
    }));
    slot.replace(Some(reload.clone()));
    scan.connect_clicked(glib::clone!(#[strong] reload, move |b| act(b, args(&["nmcli", "device", "wifi", "list", "--rescan", "yes"]), &reload)));
    hidden.connect_clicked(glib::clone!(#[strong] reload, move |b| {
        let (b, reload) = (b.clone(), reload.clone());
        prompt(window_of(&b).as_ref(), "Name of the hidden network", "", "Next", move |ssid| ask_password(&b, &ssid, true, &reload));
    }));
    let changes = gio::NetworkMonitor::default().connect_network_changed(glib::clone!(#[strong] reload, move |_, _| reload()));
    let changes = std::cell::Cell::new(Some(changes));
    let wifi = vbox!(8; row("Wi-Fi", "", &radio), hbox!(8; expand(label("Networks", &["label", "muted"])), hidden, scan), nets);
    let adapter = std::fs::read_dir("/sys/class/net").is_ok_and(|mut d| d.any(|e| e.is_ok_and(|e| e.path().join("wireless").exists())));
    wifi.set_visible(adapter);
    let page = vbox!(8; heading("Wi-Fi"), wifi);
    if !adapter { page.append(&no_adapter("Wi-Fi", " Its internet connection arrives as the wired connection below.")); }
    page.append(&heading("Connections"));
    page.append(&wired);
    page.connect_destroy(move |_| { slot.take(); if let Some(id) = changes.take() { gio::NetworkMonitor::default().disconnect(id); } });
    reload();
    page.upcast()
}

fn wifi_row(f: &[String], saved: bool, reload: &Reload) -> gtk::Box {
    let (on, ssid, signal, security) = (f[0] == "*", f[1].clone(), &f[2], f[3].clone());
    let actions = hbox!(8;);
    let main = button(if on { "Disconnect" } else { "Connect" }, if on { &[] } else { &["suggested"] });
    main.connect_clicked(glib::clone!(#[strong] ssid, #[strong] security, #[strong] reload, move |b| {
        if on { return act(b, args(&["nmcli", "connection", "down", "id", &ssid]), &reload); }
        if saved { return act(b, args(&["nmcli", "connection", "up", "id", &ssid]), &reload); }
        if security.is_empty() { return act(b, args(&["nmcli", "device", "wifi", "connect", &ssid]), &reload); }
        if security.contains("802.1X") { return alert(window_of(b).as_ref(), "This network needs a user account", &format!("Set it up in Terminal: nmcli connection edit type wifi con-name \"{ssid}\"")); }
        ask_password(b, &ssid, false, &reload);
    }));
    if saved {
        let forget = button("Forget", &["destructive"]);
        forget.connect_clicked(glib::clone!(#[strong] ssid, #[strong] reload, move |b| act(b, args(&["nmcli", "connection", "delete", "id", &ssid]), &reload)));
        actions.append(&forget);
    }
    actions.append(&main);
    row(&ssid, &format!("{}{signal}% · {}", if on { "Connected · " } else { "" }, if security.is_empty() { "Open" } else { &security }), &actions)
}

/// Why there is nothing to connect to, and what helps.
fn no_adapter(what: &str, extra: &str) -> gtk::Label {
    let vm = run(&["systemd-detect-virt", "--vm"]).is_ok();
    wrapped(&if vm { format!("A virtual machine does not see the {what} adapter of the computer it runs on.{extra} To use {what} here, plug in a USB {what} adapter and pass it on: in VirtualBox, Devices > USB.") } else { format!("This computer has no {what} adapter") }, &["muted"])
}

fn ask_password(near: &gtk::Button, ssid: &str, hidden: bool, reload: &Reload) {
    let entry = gtk::PasswordEntry::builder().show_peek_icon(true).activates_default(true).build();
    let (read, near2, ssid, reload) = (entry.clone(), near.clone(), ssid.to_string(), reload.clone());
    dialog(window_of(near).as_ref(), "Wi-Fi", &format!("Password for {ssid}"), if hidden { "Leave it empty for an open network." } else { "" }, Some(entry.upcast_ref()), &[("Cancel", ""), ("Connect", "suggested")], move |i| if i == Some(1) {
        // Sent on standard input: command lines are visible to every process.
        let (ssid, secret, w, reload) = (ssid.clone(), read.text().to_string(), window_of(&near2), reload.clone());
        near2.set_sensitive(false);
        let near = near2.clone();
        background(move || connect(&ssid, &secret, hidden), move |r| { near.set_sensitive(true); if let Err(e) = r { alert(w.as_ref(), "Could not connect", &e); } reload(); });
    });
    entry.grab_focus();
}

fn connect(ssid: &str, secret: &str, hidden: bool) -> Result<(), String> {
    use std::{io::Write, process::{Command, Stdio}};
    let mut p = Command::new("nmcli").args(["--ask", "device", "wifi", "connect", ssid, "hidden", if hidden { "yes" } else { "no" }]).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().map_err(|e| e.to_string())?;
    writeln!(p.stdin.take().expect("piped"), "{secret}").map_err(|e| e.to_string())?;
    let out = p.wait_with_output().map_err(|e| e.to_string())?;
    if out.status.success() { return Ok(()); }
    // A failed attempt leaves a profile holding the wrong password.
    let _ = run(&["nmcli", "connection", "delete", "id", ssid]);
    Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
}

fn details(near: &gtk::Button, device: &str, connection: &str, reload: &Reload) {
    let text = run(&["nmcli", "-t", "-f", "GENERAL.HWADDR,IP4,IP6.ADDRESS", "device", "show", device]).unwrap_or_else(|e| e);
    let info: String = text.lines().map(|l| { let (k, v) = l.split_once(':').unwrap_or((l, "")); format!("{:<20} {}\n", k.trim_start_matches("GENERAL."), v.replace("\\:", ":")) }).collect();
    let dns = gtk::Entry::builder().placeholder_text("Automatic").text(run(&["nmcli", "-g", "ipv4.dns", "connection", "show", "id", connection]).unwrap_or_default().trim()).build();
    let extra = vbox!(8; wrapped(info.trim_end(), &["mono"]), label("DNS servers (comma separated)", &["label", "muted"]), dns);
    let (connection, reload, near2) = (connection.to_string(), reload.clone(), near.clone());
    dialog(window_of(near).as_ref(), "Connection", device, "", Some(extra.upcast_ref()), &[("Close", ""), ("Save DNS", "suggested")], move |i| if i == Some(1) {
        let list = dns.text().replace(' ', "");
        if !list.is_empty() && list.split(',').any(|a| a.parse::<std::net::Ipv4Addr>().is_err()) { return alert(window_of(&near2).as_ref(), "Not an IPv4 address", &list); }
        let ignore = if list.is_empty() { "no" } else { "yes" };
        if let Err(e) = run(&["nmcli", "connection", "modify", "id", &connection, "ipv4.dns", &list, "ipv4.ignore-auto-dns", ignore]) { return alert(window_of(&near2).as_ref(), "DNS was not changed", &e); }
        act(&near2, args(&["nmcli", "connection", "up", "id", &connection]), &reload);
    });
}

pub fn bluetooth() -> gtk::Widget {
    if std::fs::read_dir("/sys/class/bluetooth").map_or(true, |mut d| d.next().is_none()) { return vbox!(8; heading("Bluetooth"), no_adapter("Bluetooth", "")).upcast(); }
    let power = command_switch(|| run(&["bluetoothctl", "show"]).map(|o| o.contains("Powered: yes")), |on| args(&["bluetoothctl", "power", if on { "on" } else { "off" }]));
    let list = vbox!(4;);
    let scan = button("Search for devices", &[]);
    let slot: Rc<std::cell::RefCell<Option<Reload>>> = Rc::default();
    let reload: Reload = Rc::new(glib::clone!(#[weak] list, #[strong] slot, move || {
        let Some(again) = slot.borrow().clone() else { return };
        background(|| {
            let ids = |f: &str| run(&["bluetoothctl", "devices", f]).unwrap_or_default();
            let (paired, connected) = (ids("Paired"), ids("Connected"));
            run(&["bluetoothctl", "devices"]).unwrap_or_default().lines().filter_map(|l| { let mut p = l.splitn(3, ' '); p.next()?; let mac = p.next()?.to_string(); Some((p.next()?.to_string(), paired.contains(&mac), connected.contains(&mac), mac)) }).collect::<Vec<_>>()
        }, glib::clone!(#[weak] list, move |devices: Vec<(String, bool, bool, String)>| {
            clear_box(&list);
            for (name, paired, connected, mac) in devices {
                let actions = hbox!(8;);
                if paired { let b = button("Remove", &["destructive"]); b.connect_clicked(glib::clone!(#[strong] mac, #[strong] again, move |b| act(b, args(&["bluetoothctl", "remove", &mac]), &again))); actions.append(&b); }
                let b = button(if connected { "Disconnect" } else if paired { "Connect" } else { "Pair" }, if connected { &[] } else { &["suggested"] });
                if connected || paired { let argv = args(&["bluetoothctl", if connected { "disconnect" } else { "connect" }, &mac]); b.connect_clicked(glib::clone!(#[strong] again, move |b| act(b, argv.clone(), &again))); }
                else { b.connect_clicked(glib::clone!(#[strong] again, #[strong] name, #[strong] mac, move |b| pair(b, &name, &mac, &again))); }
                actions.append(&b);
                list.append(&row(&name, &format!("{mac}{}", if connected { " · Connected" } else if paired { " · Paired" } else { "" }), &actions));
            }
            if list.first_child().is_none() { list.append(&label("No devices yet", &["muted"])); }
        }));
    }));
    slot.replace(Some(reload.clone()));
    scan.connect_clicked(glib::clone!(#[strong] reload, move |b| act(b, args(&["sh", "-c", "rfkill unblock bluetooth; bluetoothctl power on && bluetoothctl --timeout 10 scan on"]), &reload)));
    reload();
    let page = vbox!(8; heading("Bluetooth"), row("Bluetooth", "", &power), hbox!(8; expand(label("Devices", &["label", "muted"])), scan), list);
    page.connect_destroy(move |_| { slot.take(); });
    page.upcast()
}

/// What bluetoothctl wants to know or show while pairing. Its questions end without a new line.
#[derive(Debug, PartialEq)]
enum Ask { Confirm(String), Show(String), Pin, Yes }
fn question(text: &str) -> Option<Ask> {
    let after = |what: &str| text.rsplit_once(what).map(|t| t.1.chars().take_while(|c| c.is_ascii_alphanumeric()).collect::<String>()).filter(|c| !c.is_empty());
    if text.contains("(yes/no)") { return Some(after("Confirm passkey ").map_or(Ask::Yes, Ask::Confirm)); }
    if text.contains("Enter PIN code:") || text.contains("Enter passkey") { return Some(Ask::Pin); }
    if !text.ends_with('\n') { return None; }
    after("Passkey: ").or_else(|| after("PIN code: ")).map(Ask::Show)
}

/// Pair, trust and connect. Runs on a thread; `ask` puts a question to the user and returns the answer.
fn pairing(mac: &str, ask: impl Fn(Ask) -> String) -> Result<(), String> {
    use std::{io::{Read, Write}, process::{Command, Stdio}};
    let mut p = Command::new("bluetoothctl").args(["--agent", "KeyboardDisplay"]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().map_err(|e| e.to_string())?;
    let (mut to, mut from) = (p.stdin.take().expect("piped"), p.stdout.take().expect("piped"));
    let result = (|| {
        writeln!(to, "pair {mac}").map_err(|e| e.to_string())?;
        let (mut seen, mut buffer) = (String::new(), [0u8; 4096]);
        loop {
            let n = from.read(&mut buffer).map_err(|e| e.to_string())?;
            if n == 0 { return Err("The Bluetooth service stopped".into()); }
            seen += &String::from_utf8_lossy(&buffer[..n]);
            if let Some(e) = seen.split("Failed to ").nth(1).filter(|e| e.contains('\n')) {
                let e = e.lines().next().unwrap_or_default();
                // Paired, but without a service to connect to, as phones are.
                if e.starts_with("connect") && e.contains("NotAvailable") { return Ok(()); }
                return Err(match e.rsplit('.').next().unwrap_or(e) { "AuthenticationFailed" | "AuthenticationRejected" | "AuthenticationCanceled" => "The device or the code was refused".into(), "ConnectionAttemptFailed" | "AuthenticationTimeout" => "The device did not answer. Is it still in pairing mode?".into(), _ => format!("Failed to {e}") });
            }
            if seen.contains("not available") { return Err("The device is out of reach. Search again.".into()); }
            if seen.contains("Pairing successful") { seen.clear(); write!(to, "trust {mac}\nconnect {mac}\n").map_err(|e| e.to_string())?; continue; }
            if seen.contains("Connection successful") { return Ok(()); }
            if let Some(q) = question(&seen) { seen.clear(); let answer = ask(q); if !answer.is_empty() { writeln!(to, "{answer}").map_err(|e| e.to_string())?; } }
        }
    })();
    let _ = writeln!(to, "quit");
    let _ = p.wait();
    result
}

fn pair(near: &gtk::Button, name: &str, mac: &str, reload: &Reload) {
    let (questions, inbox) = async_channel::unbounded::<(Ask, async_channel::Sender<String>)>();
    let (win, name, mac) = (window_of(near), name.to_string(), mac.to_string());
    let shown = Rc::new(std::cell::RefCell::new(None::<gtk::Window>));
    glib::spawn_future_local(glib::clone!(#[strong] win, #[strong] name, #[strong] shown, async move {
        while let Ok((q, reply)) = inbox.recv().await {
            let send = move |t: &str| { let _ = reply.try_send(t.into()); };
            let open = |heading: &str, body: &str, extra: Option<&gtk::Widget>, buttons: &[(&str, &str)], done: Box<dyn Fn(Option<usize>)>| dialog(win.as_ref(), "Bluetooth", heading, body, extra, buttons, done);
            match q {
                Ask::Yes => send("yes"),
                Ask::Show(code) => { send(""); shown.replace(Some(open(&format!("Type {code} on {name}"), "Then press Enter on it.", None, &[("OK", "suggested")], Box::new(|_| {})))); }
                Ask::Confirm(code) => { open(&format!("Does {name} show {code}?"), "Confirm on the device as well.", None, &[("No", ""), ("Yes", "suggested")], Box::new(move |i| send(if i == Some(1) { "yes" } else { "no" }))); }
                Ask::Pin => {
                    let entry = gtk::Entry::builder().activates_default(true).build();
                    let read = entry.clone();
                    open(&format!("Code for {name}"), "It is on the device or in its manual; 0000 and 1234 are common.", Some(entry.upcast_ref()), &[("Cancel", ""), ("Pair", "suggested")],
                        Box::new(move |i| send(if i == Some(1) { read.text().to_string() } else { "cancel".into() }.trim())));
                    entry.grab_focus();
                }
            }
        }
    }));
    near.set_sensitive(false);
    let (near, reload) = (near.clone(), reload.clone());
    background(move || pairing(&mac, |q| { let (tx, rx) = async_channel::bounded(1); let _ = questions.send_blocking((q, tx)); rx.recv_blocking().unwrap_or_default() }), move |r| {
        if let Some(w) = shown.take() { w.close(); }
        near.set_sensitive(true);
        if let Err(e) = r { alert(win.as_ref(), &format!("{name} is not connected"), &e); }
        reload();
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn pairing_questions() {
        use super::{Ask, question};
        assert_eq!(question("\x1b[0;91m[agent]\x1b[0m Confirm passkey 042817 (yes/no): "), Some(Ask::Confirm("042817".into())));
        assert_eq!(question("[agent] Accept pairing (yes/no): "), Some(Ask::Yes));
        assert_eq!(question("[agent] Enter PIN code: "), Some(Ask::Pin));
        assert_eq!(question("[agent] Passkey: 123456\n"), Some(Ask::Show("123456".into())));
        assert_eq!(question("[agent] Passkey: 12"), None);
        assert_eq!(question("Attempting to pair with 00:11\n"), None);
    }

    #[test]
    fn escaped_fields() { assert_eq!(super::fields(r"*:Cafe\: 2\\:80:WPA2"), ["*", r"Cafe: 2\", "80", "WPA2"]); }
}
