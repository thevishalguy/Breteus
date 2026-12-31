//! Date, time and location. The location is a country and city, which decide the time zone.
use crate::{heading, live_switch};
use breteus_ipc::{MANUAL_TIME, Request};
use breteus_ui::{gtk, gtk::{glib, prelude::*}, *};
use std::rc::Rc;

/// Countries with their time zones, the most populous first, from the tz database's own tables.
fn countries(names: &str, zones: &str) -> Vec<(String, Vec<String>)> {
    let rows: Vec<Vec<&str>> = zones.lines().filter(|l| !l.starts_with('#')).map(|l| l.split('\t').collect()).collect();
    let mut out: Vec<(String, Vec<String>)> = names.lines().filter(|l| !l.starts_with('#')).filter_map(|l| {
        let (code, name) = l.split_once('\t')?;
        let zones: Vec<String> = rows.iter().filter(|r| r.len() > 2 && r[0].split(',').any(|c| c == code)).map(|r| r[2].to_string()).collect();
        (!zones.is_empty()).then(|| (name.to_string(), zones))
    }).collect();
    out.sort();
    out
}
fn city(zone: &str) -> String { zone.rsplit('/').next().unwrap_or(zone).replace('_', " ") }

fn searchable(names: &[&str]) -> gtk::DropDown {
    let d = gtk::DropDown::from_strings(names);
    d.set_enable_search(true);
    d.set_expression(Some(gtk::PropertyExpression::new(gtk::StringObject::static_type(), gtk::Expression::NONE, "string")));
    d
}

fn set(near: &impl IsA<gtk::Widget>, request: Request, done: impl FnOnce(bool) + 'static) {
    let w = window_of(near);
    daemon(request, |_| {}, move |r| { if let Err(e) = &r { alert(w.as_ref(), "The setting was not changed", e); } done(r.is_ok()); });
}

fn change(near: &gtk::Button) {
    let Ok(now) = glib::DateTime::now_local() else { return };
    let calendar = gtk::Calendar::new();
    calendar.set_date(&now);
    let spin = |max: f64, value: i32, name: &str| {
        let s = gtk::SpinButton::with_range(0.0, max, 1.0);
        s.set_value(value as f64);
        s.set_wrap(true);
        s.set_orientation(gtk::Orientation::Horizontal);
        s.update_property(&[gtk::accessible::Property::Label(name)]);
        s
    };
    let (hour, minute) = (spin(23.0, now.hour(), "Hour"), spin(59.0, now.minute(), "Minute"));
    let clock = hbox!(8; hour, label(":", &["title"]), minute);
    clock.set_halign(gtk::Align::Center);
    let extra = vbox!(12; calendar, clock);
    let near2 = near.clone();
    dialog(window_of(near).as_ref(), "Date and time", "Set date and time", "", Some(extra.upcast_ref()), &[("Cancel", ""), ("Set", "suggested")], move |i| if i == Some(1) {
        let time = format!("{} {:02}:{:02}:00", calendar.date().format("%Y-%m-%d").unwrap_or_default(), hour.value_as_int(), minute.value_as_int());
        set(&near2, Request::SetTime { time }, |_| {});
    });
}

pub fn page() -> gtk::Widget {
    let now = label("", &["headline"]);
    let date = label("", &["muted"]);
    let tick = glib::clone!(#[weak] now, #[weak] date, #[upgrade_or] glib::ControlFlow::Break, move || {
        if let Ok(t) = glib::DateTime::now_local() { now.set_text(&t.format("%H:%M:%S").unwrap_or_default()); date.set_text(&t.format("%A, %-e %B %Y · %Z").unwrap_or_default()); }
        glib::ControlFlow::Continue
    });
    tick();
    glib::timeout_add_seconds_local(1, tick);

    let manual = button("Change…", &[]);
    manual.set_sensitive(std::path::Path::new(MANUAL_TIME).exists());
    manual.connect_clicked(change);
    let auto = live_switch(|| Ok(!std::path::Path::new(MANUAL_TIME).exists()), glib::clone!(#[weak] manual, move |on, done| {
        daemon(Request::SetAutoTime { enabled: on }, |_| {}, glib::clone!(#[weak] manual, move |r| { manual.set_sensitive(std::path::Path::new(MANUAL_TIME).exists()); done(r.map(drop)); }));
    }));

    let read = |f: &str| std::fs::read_to_string(format!("/usr/share/zoneinfo/{f}")).unwrap_or_default();
    let list = Rc::new(countries(&read("iso3166.tab"), &read("zone1970.tab")));
    let zone = std::fs::read_link("/etc/localtime").map(|p| p.to_string_lossy().split("zoneinfo/").last().unwrap_or_default().to_string()).unwrap_or_default();
    let here = glib::clone!(#[strong] list, move |zone: &str| list.iter().position(|c| c.1.iter().any(|z| z == zone)).map_or(0, |i| i as u32 + 1));
    let country = searchable(&["Not set"].into_iter().chain(list.iter().map(|c| c.0.as_str())).collect::<Vec<_>>());
    country.set_selected(here(&zone));
    let cities = searchable(&[]);
    // Filling the list also selects its first city; only a choice by the user should reach the system.
    let quiet = Rc::new(std::cell::Cell::new(false));
    let fill = Rc::new(glib::clone!(#[weak] cities, #[strong] list, #[strong] quiet, move |country: u32, zone: Option<&str>| {
        let zones = country.checked_sub(1).and_then(|i| list.get(i as usize)).map(|c| c.1.as_slice()).unwrap_or_default();
        quiet.set(true);
        cities.set_model(Some(&gtk::StringList::new(&zones.iter().map(|z| city(z)).collect::<Vec<_>>().iter().map(String::as_str).collect::<Vec<_>>())));
        cities.set_selected(zone.and_then(|z| zones.iter().position(|x| x == z)).unwrap_or(0) as u32);
        cities.set_sensitive(zones.len() > 1);
        quiet.set(false);
    }));
    fill(country.selected(), Some(&zone));
    let current = Rc::new(std::cell::RefCell::new(zone));
    let apply = Rc::new(glib::clone!(#[weak] country, #[weak] cities, #[strong] list, #[strong] fill, #[strong] quiet, move || {
        let Some(zone) = country.selected().checked_sub(1).and_then(|i| list.get(i as usize)).and_then(|c| c.1.get(cities.selected() as usize)) else { return };
        let (chosen, now, here, fill, quiet, country2) = (zone.clone(), current.clone(), here.clone(), fill.clone(), quiet.clone(), country.clone());
        set(&country, Request::SetTimeZone { zone: zone.clone() }, move |ok| {
            if ok { now.replace(chosen); return; }
            // Refused or cancelled: show what is still in force.
            quiet.set(true);
            country2.set_selected(here(&now.borrow()));
            fill(country2.selected(), Some(&now.borrow()));
        });
    }));
    country.connect_selected_notify(glib::clone!(#[strong] fill, #[strong] apply, #[strong] quiet, move |c| if !quiet.get() { fill(c.selected(), None); apply(); }));
    cities.connect_selected_notify(move |_| if !quiet.get() { apply(); });

    vbox!(8; heading("Now"), vbox!(4; now, date),
        heading("Date and time"), row("Set automatically", "From the internet, or from the host computer in VirtualBox", &auto), row("Set by hand", "Switch the automatic clock off first", &manual),
        heading("Location"), row("Country or region", "", &country), row("City", "Decides the time zone", &cities)).upcast()
}

#[cfg(test)]
mod tests {
    #[test]
    fn countries_with_zones() {
        let c = super::countries("# comment\nIN\tIndia\nFR\tFrance\nXX\tNowhere\nUS\tUnited States\n", "# x\nIN\t+2232+08822\tAsia/Kolkata\nFR,MC\t+4852+00220\tEurope/Paris\nUS\t+404251-0740023\tAmerica/New_York\tEastern\nUS\t+340308-1181434\tAmerica/Los_Angeles\tPacific\n");
        assert_eq!(c.iter().map(|c| c.0.as_str()).collect::<Vec<_>>(), ["France", "India", "United States"]);
        assert_eq!(c[2].1, ["America/New_York", "America/Los_Angeles"]);
        assert_eq!(super::city(&c[2].1[1]), "Los Angeles");
    }
}
