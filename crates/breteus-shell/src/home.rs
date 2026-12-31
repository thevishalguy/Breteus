//! Icons on the desktop background: the apps pinned to Home, nothing else.
use crate::{Place, drag_app, move_pin, on_app, pin_menu, popup, start, toggle_pin};
use breteus_ui::{gtk, gtk::{gdk, gio, glib, prelude::*}, *};

fn choose() {
    let apps: Vec<_> = start::apps().into_iter().filter(|a| a.id().is_some_and(|i| !config().home.pinned.iter().any(|p| *p == i))).collect();
    if apps.is_empty() { return alert(None, "Every app is already on Home", ""); }
    let names: Vec<String> = apps.iter().map(|a| a.display_name().to_string()).collect();
    let pick = gtk::DropDown::from_strings(&names.iter().map(String::as_str).collect::<Vec<_>>());
    let read = pick.clone();
    dialog(None, "Home", "Pin an app to Home", "", Some(pick.upcast_ref()), &[("Cancel", ""), ("Pin", "suggested")], move |i| if i == Some(1) && let Some(id) = apps.get(read.selected() as usize).and_then(|a| a.id()) {
        toggle_pin(Place::Home, &id);
    });
}

fn desk_icon(app: &gio::AppInfo) -> gtk::FlowBoxChild {
    let name = label(&app.display_name(), &["body-sm"]);
    name.set_xalign(0.5);
    name.set_justify(gtk::Justification::Center);
    name.set_wrap(true);
    name.set_lines(2);
    name.set_ellipsize(gtk::pango::EllipsizeMode::End);
    name.set_max_width_chars(11);
    let child = gtk::FlowBoxChild::builder().child(&vbox!(6; start::app_icon(app, 44), name)).css_classes(["desk-icon"]).tooltip_text(app.description().unwrap_or_else(|| app.display_name())).build();
    child.set_widget_name(&app.id().unwrap_or_default());
    child.update_property(&[gtk::accessible::Property::Label(&app.display_name())]);
    child.set_size_request(96, 96);
    pin_menu(&child, app, glib::clone!(#[strong] app, move || start::launch_app(&app, &[])));
    drag_app(&child, app);
    on_app(&child, Some(app), glib::clone!(#[strong] app, move |id| if let Some(before) = app.id() { move_pin(Place::Home, id, Some(&before)); }));
    child
}

pub fn home() -> gtk::Box {
    // Down the left edge first, then the next column; a double click opens, as on Windows.
    let icons = gtk::FlowBox::builder().orientation(gtk::Orientation::Vertical).homogeneous(true).activate_on_single_click(false).selection_mode(gtk::SelectionMode::Multiple)
        .max_children_per_line(100).column_spacing(4).row_spacing(4).halign(gtk::Align::Start).build();
    // The whole background takes drops and has a menu, not only the icons.
    let desk = hbox!(0; icons);
    icons.connect_child_activated(|_, c| if let Some(a) = start::apps().iter().find(|a| a.id().is_some_and(|i| i == c.widget_name())) { start::launch_app(a, &[]); });
    let fill = glib::clone!(#[weak] icons, move || {
        icons.remove_all();
        let all = start::apps();
        for app in config().home.pinned.iter().filter_map(|id| all.iter().find(|a| a.id().is_some_and(|a| a == *id))) { icons.append(&desk_icon(app)); }
    });
    let monitor = gio::AppInfoMonitor::get();
    monitor.connect_changed(glib::clone!(#[strong] fill, move |_| fill()));
    std::mem::forget(monitor);
    on_config(move |_| fill());
    // GTK puts the keyboard on the first icon, which also marks it.
    icons.connect_map(|i| { let i = i.clone(); glib::idle_add_local_once(move || { i.unselect_all(); if let Some(w) = window_of(&i) { gtk::prelude::GtkWindowExt::set_focus(&w, gtk::Widget::NONE); } }); });
    on_app(&desk, None, |id| move_pin(Place::Home, id, None));
    on_key(&icons, |icons: &gtk::FlowBox, key, _| {
        if key != gdk::Key::Delete { return false; }
        for c in icons.selected_children() { toggle_pin(Place::Home, &c.widget_name()); }
        true
    });
    let menu = gtk::GestureClick::builder().button(3).build();
    menu.connect_pressed(glib::clone!(#[weak] desk, #[weak] icons, move |_, _, x, y| if desk.pick(x, y, gtk::PickFlags::DEFAULT).is_none_or(|w| w == desk || w == icons) {
        popup(&desk, Some((x, y)), vec![("Pin an app…", Box::new(choose)), ("Open Files", Box::new(|| launch(&["breteus-files"]))), ("Open Terminal", Box::new(|| launch(&["breteus-terminal"]))),
            ("Display settings", Box::new(|| launch(&["breteus-settings", "--page", "displays"]))), ("Personalize", Box::new(|| launch(&["breteus-settings", "--page", "personalization"])))]);
    }));
    desk.add_controller(menu);
    // A click on empty space unmarks everything.
    let clear = gtk::GestureClick::new();
    clear.connect_pressed(glib::clone!(#[weak] desk, #[weak] icons, move |_, _, x, y| if desk.pick(x, y, gtk::PickFlags::DEFAULT).is_none_or(|w| w == desk) { icons.unselect_all(); }));
    desk.add_controller(clear);
    // The bars reserve their space in front of this window, so keep clear of them.
    on_config(glib::clone!(#[weak(rename_to = icons)] desk, move |c| {
        use breteus_config::Position::*;
        let p = c.taskbar.position;
        icons.set_margin_start(if p == Left { 64 } else { 12 });
        icons.set_margin_end(if p == Right { 64 } else { 12 });
        icons.set_margin_top(if p == Top { 96 } else { 48 });
        icons.set_margin_bottom(if p == Bottom { 60 } else { 12 });
    }));
    desk
}
