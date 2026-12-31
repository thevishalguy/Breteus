//! `org.freedesktop.impl.portal.FileChooser`: open and save dialogs for Chromium, Flatpaks and other portal clients.
#![allow(deprecated)] // GtkFileDialog would call back into this portal; GtkFileChooserDialog draws the dialog itself.
use breteus_ui::{gtk, gtk::{gio, glib, prelude::*}};
use std::{collections::HashMap, os::unix::ffi::OsStrExt, path::Path};

const XML: &str = r#"<node><interface name="org.freedesktop.impl.portal.FileChooser">
<method name="OpenFile"><arg type="o" direction="in"/><arg type="s" direction="in"/><arg type="s" direction="in"/><arg type="s" direction="in"/><arg type="a{sv}" direction="in"/><arg type="u" direction="out"/><arg type="a{sv}" direction="out"/></method>
<method name="SaveFile"><arg type="o" direction="in"/><arg type="s" direction="in"/><arg type="s" direction="in"/><arg type="s" direction="in"/><arg type="a{sv}" direction="in"/><arg type="u" direction="out"/><arg type="a{sv}" direction="out"/></method>
<method name="SaveFiles"><arg type="o" direction="in"/><arg type="s" direction="in"/><arg type="s" direction="in"/><arg type="s" direction="in"/><arg type="a{sv}" direction="in"/><arg type="u" direction="out"/><arg type="a{sv}" direction="out"/></method>
</interface></node>"#;
const REQUEST_XML: &str = r#"<node><interface name="org.freedesktop.impl.portal.Request"><method name="Close"/></interface></node>"#;

pub fn run(app: &gtk::Application) {
    app.connect_activate(|app| {
        std::mem::forget(app.hold());
        gio::bus_own_name(gio::BusType::Session, "org.freedesktop.impl.portal.desktop.breteus", gio::BusNameOwnerFlags::NONE, |bus, _| {
            let node = gio::DBusNodeInfo::for_xml(XML).expect("valid introspection XML");
            let iface = node.lookup_interface("org.freedesktop.impl.portal.FileChooser").expect("declared above");
            let id = bus.register_object("/org/freedesktop/portal/desktop", &iface)
                .method_call(|bus, _, _, _, method, params, call| choose(&bus, method, &params, call)).build();
            if let Err(e) = id { eprintln!("portal: {e}"); }
        }, |_, _| {}, |_, _| { eprintln!("portal: another instance owns the name"); std::process::exit(1) });
    });
}

fn path_option(options: &glib::VariantDict, key: &str) -> Option<std::path::PathBuf> {
    let bytes = options.lookup::<Vec<u8>>(key).ok()??;
    let bytes = bytes.strip_suffix(&[0]).unwrap_or(&bytes);
    Some(Path::new(std::ffi::OsStr::from_bytes(bytes)).to_path_buf())
}

fn choose(bus: &gio::DBusConnection, method: &str, params: &glib::Variant, call: gio::DBusMethodInvocation) {
    let title = params.child_value(3).str().unwrap_or("Choose a file").to_string();
    let options = glib::VariantDict::new(Some(&params.child_value(4)));
    let flag = |key: &str| options.lookup::<bool>(key).ok().flatten().unwrap_or(false);
    let text = |key: &str| options.lookup::<String>(key).ok().flatten();
    let action = match method {
        "SaveFile" => gtk::FileChooserAction::Save,
        "SaveFiles" => gtk::FileChooserAction::SelectFolder,
        _ if flag("directory") => gtk::FileChooserAction::SelectFolder,
        _ => gtk::FileChooserAction::Open,
    };
    let accept = text("accept_label").unwrap_or_else(|| if method == "OpenFile" { "Open".into() } else { "Save".into() }).replace('_', "");
    let win: gtk::FileChooserDialog = glib::Object::builder().property("title", &title).property("use-header-bar", 0)
        .property("action", action).property("select-multiple", method == "OpenFile" && flag("multiple")).property("create-folders", true)
        .property("default-width", 860).property("default-height", 560).build();
    win.add_button("Cancel", gtk::ResponseType::Cancel);
    win.add_button(&accept, gtk::ResponseType::Accept).add_css_class("suggested");
    win.set_default_response(gtk::ResponseType::Accept);

    if let Some(folder) = path_option(&options, "current_folder") { let _ = win.set_current_folder(Some(&gio::File::for_path(folder))); }
    if let Some(file) = path_option(&options, "current_file") { let _ = win.set_file(&gio::File::for_path(file)); }
    if let Some(name) = text("current_name") { win.set_current_name(&name); }
    let filters: Vec<(String, Vec<(u32, String)>)> = options.lookup("filters").ok().flatten().unwrap_or_default();
    for (name, rules) in &filters {
        let f = gtk::FileFilter::new();
        f.set_name(Some(name));
        for (kind, pattern) in rules { if *kind == 0 { f.add_pattern(pattern) } else { f.add_mime_type(pattern) } }
        win.add_filter(&f);
    }

    // The caller can cancel through a request object at the handle it passed.
    let handle = params.child_value(0).str().unwrap_or("/").to_string();
    let node = gio::DBusNodeInfo::for_xml(REQUEST_XML).expect("valid introspection XML");
    let request = bus.register_object(&handle, &node.lookup_interface("org.freedesktop.impl.portal.Request").expect("declared above"))
        .method_call(glib::clone!(#[weak] win, move |_, _, _, _, _, _, c| { win.response(gtk::ResponseType::Cancel); c.return_value(None); })).build().ok();
    let names: Vec<Vec<u8>> = options.lookup("files").ok().flatten().unwrap_or_default();
    let state = std::cell::RefCell::new(Some((call, request)));
    win.connect_response(glib::clone!(#[strong] bus, #[strong(rename_to = saving)] (method == "SaveFiles"), move |win, response| {
        let Some((call, request)) = state.take() else { return };
        if let Some(id) = request { let _ = bus.unregister_object(id); }
        let list = win.files();
        let mut uris: Vec<String> = (0..list.n_items()).filter_map(|i| Some(list.item(i).and_downcast::<gio::File>()?.uri().into())).collect();
        if saving && let Some(folder) = win.file() {
            uris = names.iter().map(|n| folder.child(Path::new(std::ffi::OsStr::from_bytes(n.strip_suffix(&[0]).unwrap_or(n)))).uri().into()).collect();
        }
        let ok = response == gtk::ResponseType::Accept && !uris.is_empty();
        let mut results: HashMap<&str, glib::Variant> = HashMap::new();
        if ok { results.insert("uris", uris.to_variant()); results.insert("writable", true.to_variant()); }
        call.return_value(Some(&(!ok as u32, results).to_variant()));
        win.destroy();
    }));
    win.present();
}
