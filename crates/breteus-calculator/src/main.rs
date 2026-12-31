//! Calculator: normal, scientific, programmer, graph, and a graph lab with sliders in the manner of Desmos.
mod expr;
mod graph;
mod lab;
mod lab_ui;
mod pad;
mod plot;
mod programmer;
mod programmer_ui;

use breteus_ui::{gtk, gtk::{gio, glib, prelude::*}, *};

type Build = fn() -> gtk::Widget;
/// Id, title, whether it wants the whole screen, page.
const MODES: [(&str, &str, bool, Build); 5] = [
    ("normal", "Normal", false, pad::normal), ("scientific", "Scientific", false, pad::scientific), ("programmer", "Programmer", false, programmer_ui::page),
    ("graph", "Graph", true, graph::page), ("lab", "Graph Lab", true, lab_ui::page),
];

fn main() -> glib::ExitCode {
    let app = application("org.breteus.Calculator", gio::ApplicationFlags::HANDLES_COMMAND_LINE);
    quit_shortcut(&app);
    app.connect_command_line(|app, line| {
        let args = line.arguments();
        let mode = args.iter().position(|a| a == "--mode").and_then(|i| args.get(i + 1)).map(|m| m.to_string_lossy().into_owned());
        if app.windows().is_empty() { window(app); }
        if let Some(w) = app.windows().first() {
            if let Some(m) = mode { let _ = w.activate_action("win.mode", Some(&m.to_variant())); }
            w.present();
        }
        glib::ExitCode::SUCCESS
    });
    app.run()
}

fn state_file() -> std::path::PathBuf { glib::user_data_dir().join("breteus/calculator-mode") }

fn window(app: &gtk::Application) {
    let win = gtk::ApplicationWindow::builder().application(app).title("Calculator").default_width(820).default_height(600).build();
    let stack = gtk::Stack::builder().hexpand(true).vexpand(true).build();
    let tabs = hbox!(4;);
    tabs.add_css_class("toolbar");
    for (id, title, _, _) in MODES {
        let b = gtk::ToggleButton::builder().label(title).css_classes(["mode"]).focus_on_click(false).build();
        b.set_action_name(Some("win.mode"));
        b.set_action_target_value(Some(&id.to_variant()));
        tabs.append(&b);
    }
    win.set_child(Some(&vbox!(0; tabs, stack)));
    let mode = gio::SimpleAction::new_stateful("mode", Some(glib::VariantTy::STRING), &"".to_variant());
    mode.connect_change_state(glib::clone!(#[weak] win, #[weak] stack, move |a, v| {
        let Some((id, _, large, build)) = v.and_then(|v| v.str()).and_then(|v| MODES.iter().find(|m| m.0 == v)) else { return };
        let before = MODES.iter().find(|m| a.state().is_some_and(|s| s.str() == Some(m.0))).is_some_and(|m| m.2);
        a.set_state(&id.to_variant());
        // Built when first opened: the graphs are not needed for a sum.
        if stack.child_by_name(id).is_none() { stack.add_named(&build(), Some(id)); }
        stack.set_visible_child_name(id);
        // A graph gets all the room there is. A window that grew by itself could reach beyond the screen.
        if *large { win.maximize(); } else if before { win.unmaximize(); }
        if let Some(c) = stack.visible_child() { c.child_focus(gtk::DirectionType::TabForward); }
        if let Err(e) = breteus_ui::write_file(&state_file(), id.as_bytes()) { eprintln!("mode not saved: {e}"); }
    }));
    win.add_action(&mode);
    let last = std::fs::read_to_string(state_file()).unwrap_or_default();
    mode.change_state(&MODES.iter().find(|m| m.0 == last).map_or("normal", |m| m.0).to_variant());
    // GTK puts the keyboard on the first tab when the window appears; the line to type in is of more use.
    win.connect_map(glib::clone!(#[weak] stack, move |_| { glib::idle_add_local_once(move || if let Some(c) = stack.visible_child() { c.child_focus(gtk::DirectionType::TabForward); }); }));
    for (i, m) in MODES.iter().enumerate() { app.set_accels_for_action(&format!("win.mode::{}", m.0), &[&format!("<Alt>{}", i + 1)]); }
}

/// A key of the keypad. It leaves the cursor in the line above.
pub fn key(text: &str, class: &str, tip: &str, run: impl Fn() + 'static) -> gtk::Button {
    let b = gtk::Button::builder().label(text).css_classes(["key", class]).focus_on_click(false).focusable(false).hexpand(true).vexpand(true).build();
    if !tip.is_empty() { b.set_tooltip_text(Some(tip)); b.update_property(&[gtk::accessible::Property::Label(tip)]); }
    b.connect_clicked(move |_| run());
    b
}

/// Write at the cursor, over the selection. `|` in the text is where the cursor ends up.
pub fn insert(entry: &gtk::Entry, text: &str) {
    entry.delete_selection();
    let mut at = entry.position();
    let place = text.find('¦').map(|i| text[..i].chars().count() as i32);
    let start = at;
    entry.insert_text(&text.replace('¦', ""), &mut at);
    entry.set_position(place.map_or(at, |p| start + p));
}
