//! The firewall: defaults, rules, which programs wait for connections, and what was refused.
use crate::{choice, heading, live_switch};
use breteus_ipc::{Request, call, firewall::{Firewall, Rule}};
use breteus_ui::{gtk, gtk::{glib, prelude::*}, *};
use std::rc::Rc;

/// Name, ports, protocol.
const SERVICES: [(&str, &str, &str); 11] = [("Something else", "", ""), ("SSH (remote terminal)", "22", "tcp"), ("Web server", "80,443", "tcp"), ("File sharing (Samba)", "139,445", "tcp"), ("Remote desktop", "3389", "tcp"), ("VNC (screen sharing)", "5900:5910", "tcp"),
    ("Printing", "631", "tcp"), ("Finding devices nearby (mDNS)", "5353", "udp"), ("Steam Remote Play", "27031:27036", "udp"), ("Minecraft server", "25565", "tcp"), ("Mail sending (often misused)", "25", "tcp")];

type Refresh = Rc<dyn Fn()>;

fn load() -> Result<Firewall, String> {
    let mut answer = String::new();
    call(&Request::Firewall, |l| answer = l)?;
    serde_json::from_str(&answer).map_err(|e| e.to_string())
}

fn change(near: &impl IsA<gtk::Widget>, request: Request, refresh: &Refresh) {
    let (w, refresh) = (window_of(near), refresh.clone());
    daemon(request, |_| {}, move |r| { if let Err(e) = r { alert(w.as_ref(), "The firewall was not changed", &e); } refresh(); });
}

pub fn page() -> gtk::Widget {
    let body = vbox!(8; label("Reading the firewall…", &["muted"]));
    let slot: Rc<std::cell::RefCell<Option<Refresh>>> = Rc::default();
    let refresh: Refresh = Rc::new(glib::clone!(#[weak] body, #[strong] slot, move || background(load, glib::clone!(#[weak] body, #[strong] slot, move |r| {
        clear_box(&body);
        let Some(refresh) = slot.borrow().clone() else { return };
        match r { Ok(f) => fill(&body, &f, &refresh), Err(e) => body.append(&wrapped(&e, &["error-text"])) }
    }))));
    slot.replace(Some(refresh.clone()));
    refresh();
    body.upcast()
}

fn fill(body: &gtk::Box, f: &Firewall, refresh: &Refresh) {
    let again = icon_button("refresh", "Refresh");
    again.connect_clicked(glib::clone!(#[strong] refresh, move |_| refresh()));
    body.append(&hbox!(8; expand(heading("Firewall")), again));

    let state = f.enabled;
    let on = live_switch(move || Ok(state), glib::clone!(#[strong] refresh, move |enabled, done| { let refresh = refresh.clone(); daemon(Request::SetFirewall { enabled }, |_| {}, move |r| { done(r.map(drop)); refresh(); }); }));
    body.append(&row("Firewall", if f.enabled { "On. The rules below decide what gets through." } else { "Off. Every program here can be reached from the network." }, &on));
    let (incoming, outgoing) = (f.allow_incoming, f.allow_outgoing);
    let ways = [("Block", false), ("Allow", true)];
    let pick = |now: bool, make: fn(bool, bool, bool) -> Request| choice(&ways, now as usize, glib::clone!(#[strong] refresh, move |d, v| change(d, make(v, incoming, outgoing), &refresh)));
    body.append(&row("Incoming connections", "From other computers to this one, when no rule fits. Block is the safe choice.", &pick(incoming, |v, _, o| Request::SetFirewallDefaults { allow_incoming: v, allow_outgoing: o })));
    body.append(&row("Outgoing connections", "From this computer to others, when no rule fits. Block also stops the web until rules allow it.", &pick(outgoing, |v, i, _| Request::SetFirewallDefaults { allow_incoming: i, allow_outgoing: v })));
    let logging = f.logging;
    let log = live_switch(move || Ok(logging), glib::clone!(#[strong] refresh, move |enabled, done| { let refresh = refresh.clone(); daemon(Request::SetFirewallLog { enabled }, |_| {}, move |r| { done(r.map(drop)); refresh(); }); }));
    body.append(&row("Record blocked connections", "Shown at the end of this page", &log));

    let add = button("Add rule…", &["suggested"]);
    add.connect_clicked(glib::clone!(#[strong] refresh, move |b| ask(b, Rule { allow: true, incoming: true, ..Rule::default() }, &refresh)));
    let reset = button("Reset…", &[]);
    reset.connect_clicked(glib::clone!(#[strong] refresh, move |b| {
        let (near, refresh) = (b.clone(), refresh.clone());
        confirm(window_of(b).as_ref(), "Reset the firewall?", "Every rule is removed, incoming connections are blocked, outgoing ones are allowed, and the firewall is on.", "Reset", move || change(&near, Request::ResetFirewall, &refresh));
    }));
    body.append(&hbox!(8; expand(heading("Rules")), reset, add));
    if f.rules.is_empty() { body.append(&label("No rules. The two choices above apply to everything.", &["muted"])); }
    else if f.rules.len() > 1 { body.append(&label("When two rules fit, the upper one decides.", &["body-sm", "muted"])); }
    for (line, r) in &f.rules {
        let gone = icon_button("delete", "Remove this rule");
        gone.connect_clicked(glib::clone!(#[strong] line, #[strong] refresh, move |b| change(b, Request::RemoveFirewallRule { line: line.clone() }, &refresh)));
        let verdict = label(if r.allow { "ALLOW" } else { "BLOCK" }, &["mono", if r.allow { "success-text" } else { "error-text" }]);
        body.append(&row(if r.name.is_empty() { "Rule" } else { &r.name }, &describe(r), &hbox!(12; verdict, gone)));
    }

    body.append(&heading("Programs that wait for connections"));
    let (open, inside): (Vec<_>, Vec<_>) = f.listening.iter().partition(|l| !l.local);
    if open.is_empty() { body.append(&label("None that other computers could reach.", &["muted"])); }
    for l in open {
        let reachable = f.reachable(l);
        let rule = Rule { allow: !reachable, incoming: true, ports: l.port.to_string(), protocol: l.protocol.clone(), name: l.program.chars().filter(|c| c.is_alphanumeric() || " -_.".contains(*c)).take(40).collect(), ..Rule::default() };
        let act = button(if reachable { "Block" } else { "Allow…" }, &[]);
        act.connect_clicked(glib::clone!(#[strong] refresh, move |b| if rule.allow { ask(b, rule.clone(), &refresh) } else { change(b, Request::AddFirewallRule { rule: rule.clone() }, &refresh) }));
        act.set_visible(f.enabled);
        let state = label(if reachable { "REACHABLE" } else { "BLOCKED" }, &["mono", if reachable { "warning-text" } else { "success-text" }]);
        body.append(&row(&l.program, &format!("Port {} · {}", l.port, l.protocol.to_uppercase()), &hbox!(12; state, act)));
    }
    if !inside.is_empty() {
        let mut names: Vec<String> = inside.iter().map(|l| format!("{} ({})", l.program, l.port)).collect();
        names.sort();
        names.dedup();
        body.append(&wrapped(&format!("Only for this computer itself: {}", names.join(", ")), &["body-sm", "muted"]));
    }

    body.append(&heading("Recently blocked"));
    if f.blocked.is_empty() { body.append(&label(if f.logging { "Nothing since the computer started." } else { "Recording is off." }, &["muted"])); }
    for b in &f.blocked {
        let when = glib::DateTime::from_unix_local(b.time).and_then(|t| t.format("%H:%M")).unwrap_or_default();
        let times = if b.count > 1 { format!("{} times, last {when}", b.count) } else { when.to_string() };
        body.append(&row(&format!("{} {}", if b.incoming { "From" } else { "To" }, b.address), &if b.port > 0 { format!("Port {} · {}", b.port, b.protocol.to_uppercase()) } else { b.protocol.to_uppercase() }, &label(&times, &["mono", "muted"])));
    }
}

fn describe(r: &Rule) -> String {
    let ports = if r.ports.is_empty() { "every port".into() } else { format!("port {}", r.ports.replace(':', " to ").replace(',', ", ")) };
    let who = if r.address.is_empty() { "any computer" } else { &r.address };
    let protocol = if r.protocol.is_empty() { String::new() } else { format!(" · {}", r.protocol.to_uppercase()) };
    if r.incoming { format!("Incoming from {who} to {ports}{protocol}") } else { format!("Outgoing to {who}, {ports}{protocol}") }
}

fn ask(near: &gtk::Button, start: Rule, refresh: &Refresh) {
    let names: Vec<&str> = SERVICES.iter().map(|s| s.0).collect();
    let service = gtk::DropDown::from_strings(&names);
    let action = gtk::DropDown::from_strings(&["Allow", "Block"]);
    action.set_selected(!start.allow as u32);
    let way = gtk::DropDown::from_strings(&["Incoming (to this computer)", "Outgoing (from this computer)"]);
    way.set_selected(!start.incoming as u32);
    let protocol = gtk::DropDown::from_strings(&["TCP and UDP", "TCP", "UDP"]);
    let number = |p: &str| match p { "tcp" => 1, "udp" => 2, _ => 0 };
    protocol.set_selected(number(&start.protocol));
    let entry = |text: &str, hint: &str| gtk::Entry::builder().text(text).placeholder_text(hint).activates_default(true).hexpand(true).build();
    let (ports, address, name) = (entry(&start.ports, "80, or 80,443, or 6000:6010"), entry(&start.address, "Any computer"), entry(&start.name, "What it is for"));
    service.connect_selected_notify(glib::clone!(#[weak] ports, #[weak] name, #[weak] protocol, move |s| {
        let (title, p, proto) = SERVICES[s.selected() as usize];
        if p.is_empty() { return; }
        ports.set_text(p);
        name.set_text(title);
        protocol.set_selected(number(proto));
    }));
    let grid = gtk::Grid::builder().column_spacing(12).row_spacing(8).build();
    let rows: [(&str, &gtk::Widget); 7] = [("Service", service.upcast_ref()), ("Action", action.upcast_ref()), ("Direction", way.upcast_ref()), ("Port", ports.upcast_ref()), ("Protocol", protocol.upcast_ref()), ("Other computer", address.upcast_ref()), ("Name", name.upcast_ref())];
    for (i, (text, w)) in rows.into_iter().enumerate() {
        w.update_property(&[gtk::accessible::Property::Label(text)]);
        grid.attach(&label(text, &["label", "muted"]), 0, i as i32, 1, 1);
        grid.attach(w, 1, i as i32, 1, 1);
    }
    let (near, refresh) = (near.clone(), refresh.clone());
    dialog(window_of(&near).as_ref(), "Firewall", "Add a rule", "", Some(grid.upcast_ref()), &[("Cancel", ""), ("Add", "suggested")], move |i| if i == Some(1) {
        let text = |e: &gtk::Entry| e.text().trim().to_string();
        let rule = Rule { allow: action.selected() == 0, incoming: way.selected() == 0, ports: text(&ports).replace(' ', "").replace('-', ":"), protocol: ["", "tcp", "udp"][protocol.selected() as usize].into(), address: text(&address), name: text(&name) };
        if let Err(e) = rule.check() { return alert(window_of(&near).as_ref(), "The rule was not added", e); }
        change(&near, Request::AddFirewallRule { rule }, &refresh);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_service_is_a_valid_rule() {
        for (name, ports, protocol) in &SERVICES[1..] { assert_eq!(Rule { name: name.to_string(), ports: ports.to_string(), protocol: protocol.to_string(), ..Rule::default() }.check(), Ok(()), "{name}"); }
    }
}
