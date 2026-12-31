//! Polkit authentication agent. Passwords go straight to polkit's own PAM helper; this process never decides anything.
use breteus_ui::{gtk, gtk::{gio, glib, prelude::*}, *};
use std::{cell::RefCell, collections::HashMap, io::{BufRead, BufReader, Write}, os::unix::net::UnixStream, rc::Rc};

const PATH: &str = "/org/breteus/PolicyKit1/AuthenticationAgent";
const HELPER: &str = "/run/polkit/agent-helper.socket";
const XML: &str = r#"<node><interface name="org.freedesktop.PolicyKit1.AuthenticationAgent">
<method name="BeginAuthentication"><arg type="s" direction="in"/><arg type="s" direction="in"/><arg type="s" direction="in"/>
<arg type="a{ss}" direction="in"/><arg type="s" direction="in"/><arg type="a(sa{sv})" direction="in"/></method>
<method name="CancelAuthentication"><arg type="s" direction="in"/></method></interface></node>"#;

type Open = Rc<RefCell<HashMap<String, gtk::Window>>>;

pub fn run(app: &gtk::Application) {
    app.connect_activate(|app| {
        std::mem::forget(app.hold());
        if let Err(e) = register() { eprintln!("polkit agent: {e}"); std::process::exit(1); }
    });
}

fn register() -> Result<(), Box<dyn std::error::Error>> {
    let bus = gio::bus_get_sync(gio::BusType::System, gio::Cancellable::NONE)?;
    let open: Open = Rc::default();
    let node = gio::DBusNodeInfo::for_xml(XML)?;
    let iface = node.lookup_interface("org.freedesktop.PolicyKit1.AuthenticationAgent").expect("declared above");
    bus.register_object(PATH, &iface).method_call(move |_, _, _, _, method, params, call| match method {
        "BeginAuthentication" => begin(&open, &params, call),
        _ => {
            if let Some(w) = params.child_value(0).str().and_then(|c| open.borrow_mut().remove(c)) { w.close(); }
            call.return_value(None);
        }
    }).build()?;

    // The agent runs as a user service, which has no XDG_SESSION_ID of its own.
    let session = std::env::var("XDG_SESSION_ID").or_else(|_| breteus_ui::run(&["loginctl", "show-user", &user_name(), "-p", "Display", "--value"]))?;
    let subject = ("unix-session", HashMap::from([("session-id", session.trim().to_variant())]));
    bus.call_sync(Some("org.freedesktop.PolicyKit1"), "/org/freedesktop/PolicyKit1/Authority", "org.freedesktop.PolicyKit1.Authority",
        "RegisterAuthenticationAgent", Some(&(subject, "en_US.UTF-8", PATH).to_variant()), None, gio::DBusCallFlags::NONE, 5000, gio::Cancellable::NONE)?;
    // Nothing else holds the connection, and polkit forgets the agent as soon as it closes.
    std::mem::forget(bus);
    Ok(())
}

/// Prefer the logged-in user when they may approve; otherwise the first administrator offered.
fn pick_user(identities: &glib::Variant) -> Option<String> {
    let users: Vec<String> = identities.iter().filter(|i| i.child_value(0).str() == Some("unix-user"))
        .filter_map(|i| glib::VariantDict::new(Some(&i.child_value(1))).lookup::<u32>("uid").ok().flatten())
        .filter_map(|uid| std::fs::read_to_string("/etc/passwd").ok()?.lines()
            .find(|l| l.split(':').nth(2) == Some(&uid.to_string())).and_then(|l| l.split(':').next().map(str::to_string)))
        .collect();
    users.iter().find(|u| **u == user_name()).or(users.first()).cloned()
}

fn begin(open: &Open, params: &glib::Variant, call: gio::DBusMethodInvocation) {
    let text = |i| params.child_value(i).str().unwrap_or_default().to_string();
    let (action, message, cookie) = (text(0), text(1), text(4));
    let failed = |call: gio::DBusMethodInvocation, name: &str, m: &str| call.return_dbus_error(&format!("org.freedesktop.PolicyKit1.Error.{name}"), m);
    let Some(user) = pick_user(&params.child_value(5)) else { return failed(call, "Failed", "no usable administrator") };

    let entry = gtk::PasswordEntry::builder().show_peek_icon(true).activates_default(true).placeholder_text(format!("Password for {user}")).build();
    entry.update_property(&[gtk::accessible::Property::Label("Password")]);
    let status = wrapped(&action, &["mono", "muted"]);
    let extra = vbox!(8; entry, status);
    let call = Rc::new(RefCell::new(Some(call)));

    let win = dialog(None, "Security Prompt", "Administrator password needed", &message, Some(extra.upcast_ref()), &[("Cancel", "")], {
        let (open, cookie, call) = (open.clone(), cookie.clone(), call.clone());
        move |_| {
            open.borrow_mut().remove(&cookie);
            if let Some(c) = call.take() { c.return_dbus_error("org.freedesktop.PolicyKit1.Error.Cancelled", "dismissed"); }
        }
    });
    open.borrow_mut().insert(cookie.clone(), win.clone());

    let allow = button("Allow", &["suggested"]);
    if let Some(actions) = extra.parent().and_then(|p| p.last_child()).and_downcast::<gtk::Box>() { actions.append(&allow); }
    win.set_default_widget(Some(&allow));
    allow.connect_clicked(glib::clone!(#[weak] entry, #[weak] status, #[weak] win, move |allow| {
        let password = entry.text().to_string();
        entry.set_sensitive(false);
        allow.set_sensitive(false);
        status.set_text("Checking…");
        let (user, cookie, call, allow) = (user.clone(), cookie.clone(), call.clone(), allow.clone());
        background(move || verify(&user, &cookie, &password), move |result| match result {
            Ok(()) => { if let Some(c) = call.take() { c.return_value(None); } win.close(); }
            Err(e) => {
                status.set_text(&e);
                status.set_css_classes(&["mono", "error-text", "shake"]);
                entry.set_text("");
                entry.set_sensitive(true);
                allow.set_sensitive(true);
                entry.grab_focus();
            }
        });
    }));
    entry.grab_focus();
}

fn verify(user: &str, cookie: &str, password: &str) -> Result<(), String> {
    let mut helper = UnixStream::connect(HELPER).map_err(|e| format!("Authentication service: {e}"))?;
    write!(helper, "{user}\n{cookie}\n").map_err(|e| e.to_string())?;
    let mut writer = helper.try_clone().map_err(|e| e.to_string())?;
    for line in BufReader::new(helper).lines() {
        let line = line.map_err(|e| e.to_string())?;
        if line.starts_with("PAM_PROMPT_ECHO_") { writeln!(writer, "{password}").map_err(|e| e.to_string())?; }
        else if line == "SUCCESS" { return Ok(()); }
        else if line == "FAILURE" { break; }
    }
    Err("Wrong password".into())
}
