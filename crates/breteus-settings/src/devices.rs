//! Sound, displays, keyboard and pointer.
use crate::{choice, heading, save, slider};
use breteus_config::{Keymap, Output};
use breteus_ui::{gtk, gtk::{glib, prelude::*}, *};
use serde_json::Value;
use std::rc::Rc;

// ---- Sound ----

struct Node { id: u64, class: String, name: String, media: String, volume: f64, mute: bool, default: bool }

fn nodes() -> Vec<Node> { run(&["pw-dump"]).ok().and_then(|t| serde_json::from_str(&t).ok()).map(|v: Value| parse_nodes(&v)).unwrap_or_default() }
fn parse_nodes(dump: &Value) -> Vec<Node> {
    let items = dump.as_array().map(Vec::as_slice).unwrap_or_default();
    let default = |key: &str| items.iter().filter(|o| o["type"] == "PipeWire:Interface:Metadata").flat_map(|o| o["metadata"].as_array().into_iter().flatten())
        .find(|m| m["key"] == key).and_then(|m| m["value"]["name"].as_str()).unwrap_or_default().to_string();
    let defaults = [default("default.audio.sink"), default("default.audio.source")];
    items.iter().filter(|o| o["type"] == "PipeWire:Interface:Node").filter_map(|o| {
        let p = &o["info"]["props"];
        let s = |k: &str| p[k].as_str().unwrap_or_default().to_string();
        let class = s("media.class");
        if !["Audio/Sink", "Audio/Source", "Stream/Output/Audio"].contains(&class.as_str()) { return None; }
        let state = o["info"]["params"]["Props"].as_array().into_iter().flatten().find(|x| x["channelVolumes"].is_array());
        // PipeWire stores cubic volumes; wpctl and every slider show the cube root.
        let volume = state.and_then(|x| x["channelVolumes"][0].as_f64()).unwrap_or(1.0).cbrt();
        let name = [s("node.description"), s("application.name"), s("node.name")].into_iter().find(|n| !n.is_empty()).unwrap_or_default();
        Some(Node { id: o["id"].as_u64()?, default: defaults.contains(&s("node.name")), class, name, media: s("media.name"), volume, mute: state.is_some_and(|x| x["mute"] == true) })
    }).collect()
}

pub fn sound() -> gtk::Widget {
    let page = vbox!(8;);
    fill_sound(&page);
    page.upcast()
}
fn fill_sound(page: &gtk::Box) {
    background(nodes, glib::clone!(#[weak] page, move |all| {
        clear_box(&page);
        let refresh = button("Refresh", &[]);
        refresh.connect_clicked(glib::clone!(#[weak] page, move |_| fill_sound(&page)));
        page.append(&hbox!(8; expand(heading("Output")), refresh));
        for (class, title, empty) in [("Audio/Sink", "", "No output device"), ("Audio/Source", "Input", "No microphone"), ("Stream/Output/Audio", "Apps", "Nothing is playing")] {
            if !title.is_empty() { page.append(&heading(title)); }
            let mut first: Option<gtk::CheckButton> = None;
            let mut any = false;
            for n in all.iter().filter(|n| n.class == class) {
                any = true;
                let id = n.id.to_string();
                let controls = hbox!(12;);
                if class != "Stream/Output/Audio" {
                    let pick = gtk::CheckButton::builder().label("Default").active(n.default).build();
                    pick.set_group(first.as_ref());
                    first.get_or_insert(pick.clone());
                    let id = id.clone();
                    pick.connect_toggled(move |b| if b.is_active() { launch(&["wpctl", "set-default", &id]); });
                    controls.append(&pick);
                }
                let mute = gtk::CheckButton::builder().label("Mute").active(n.mute).build();
                let mid = id.clone();
                mute.connect_toggled(move |b| launch(&["wpctl", "set-mute", &mid, if b.is_active() { "1" } else { "0" }]));
                controls.append(&mute);
                controls.append(&slider(0.0, 100.0, 1.0, n.volume * 100.0, move |_, v| launch(&["wpctl", "set-volume", &id, &format!("{:.2}", v / 100.0)])));
                page.append(&row(&n.name, &n.media, &controls));
            }
            if !any { page.append(&label(empty, &["muted"])); }
        }
        let test = button("Record 3 seconds and play back", &[]);
        test.set_sensitive(all.iter().any(|n| n.class == "Audio/Source"));
        test.connect_clicked(|b| {
            b.set_sensitive(false);
            b.set_label("Recording…");
            let b = b.clone();
            background(|| {
                let file = glib::user_runtime_dir().join("breteus-mic-test.wav");
                let f = file.to_string_lossy().into_owned();
                // pw-record runs until stopped, so timeout's exit status 124 is the normal ending.
                let _ = run(&["timeout", "-s", "INT", "3", "pw-record", &f]);
                let r = run(&["pw-play", &f]).map(drop);
                let _ = std::fs::remove_file(&file);
                r
            }, move |r| { b.set_sensitive(true); b.set_label("Record 3 seconds and play back"); if let Err(e) = r { alert(window_of(&b).as_ref(), "The test failed", &e); } });
        });
        page.append(&row("Microphone test", "", &test));
    }));
}

// ---- Displays ----

fn outputs() -> Result<Vec<Value>, String> {
    let v: Value = serde_json::from_str(&run(&["wlr-randr", "--json"])?).map_err(|e| e.to_string())?;
    Ok(v.as_array().cloned().unwrap_or_default().into_iter().filter(|o| o["enabled"] == true).collect())
}

pub fn displays() -> gtk::Widget {
    let page = vbox!(8;);
    let c = config();
    let list = vbox!(8;);
    match outputs() {
        Err(e) => list.append(&wrapped(&e, &["error-text"])),
        Ok(all) => {
            let count = all.len();
            for o in all { list.append(&display(&o, count)); }
        }
    }
    let night = gtk::Switch::builder().active(c.display.night_light).build();
    night.connect_active_notify(|s| { let on = s.is_active(); save(s, |c| c.display.night_light = on) });
    let warmth = slider(1000.0, 6500.0, 100.0, c.display.night_temperature as f64, |w, v| save(w, |c| c.display.night_temperature = v as u32));
    page.append(&heading("Displays"));
    page.append(&list);
    page.append(&heading("Night light"));
    page.append(&row("Warm colours", "Less blue light, easier on the eyes in the evening", &night));
    page.append(&row("Temperature (K)", "Lower is warmer", &warmth));
    page.upcast()
}

fn display(o: &Value, count: usize) -> gtk::Box {
    let name = o["name"].as_str().unwrap_or_default().to_string();
    let modes: Vec<(String, bool)> = o["modes"].as_array().into_iter().flatten()
        .map(|m| (format!("{}x{}@{:.6}Hz", m["width"], m["height"], m["refresh"].as_f64().unwrap_or(0.0)), m["current"] == true)).collect();
    let labels: Vec<String> = modes.iter().map(|m| { let (size, hz) = m.0.split_once('@').unwrap_or((&m.0, "")); format!("{size} · {:.0} Hz", hz.trim_end_matches("Hz").parse::<f64>().unwrap_or(0.0)) }).collect();
    let state = Rc::new(std::cell::RefCell::new(Output { name: name.clone(), mode: modes.iter().find(|m| m.1).or(modes.first()).map(|m| m.0.clone()).unwrap_or_default(), scale: o["scale"].as_f64().unwrap_or(1.0),
        x: o["position"]["x"].as_i64().unwrap_or(0) as i32, y: o["position"]["y"].as_i64().unwrap_or(0) as i32 }));
    let apply = {
        let state = state.clone();
        Rc::new(move |w: &gtk::Widget, was: usize, change: &dyn Fn(&mut Output)| {
            let old = state.borrow().clone();
            change(&mut state.borrow_mut());
            let new = state.borrow().clone();
            if new == old { return; }
            let put = |w: &gtk::Widget, o: Output| save(w, move |c| { c.display.outputs.retain(|x| x.name != o.name); c.display.outputs.push(o); });
            put(w, new);
            // A mode the monitor cannot show would leave no way back, so undo unless confirmed.
            let (state, w2) = (state.clone(), w.clone());
            let kept = Rc::new(std::cell::Cell::new(false));
            let undo = glib::clone!(#[strong] kept, move || if !kept.replace(true) {
                state.replace(old.clone());
                put(&w2, old.clone());
                if let Some(d) = w2.downcast_ref::<gtk::DropDown>() { d.set_selected(was as u32); }
            });
            let k = kept.clone();
            let u = undo.clone();
            let ask = dialog(window_of(w).as_ref(), "Displays", "Keep these display settings?", "They are undone in 15 seconds.", None, &[("Undo", ""), ("Keep", "suggested")], move |i| if i == Some(1) { k.set(true) } else { u() });
            glib::timeout_add_seconds_local_once(15, move || if !kept.get() { undo(); ask.close(); });
        })
    };
    let current = modes.iter().position(|m| m.1).unwrap_or(0);
    let options: Vec<(&str, String)> = labels.iter().zip(&modes).map(|(l, m)| (l.as_str(), m.0.clone())).collect();
    let mode = choice(&options, current, glib::clone!(#[strong] apply, #[strong] state, move |w, m| {
        let was = modes.iter().position(|x| x.0 == state.borrow().mode).unwrap_or(0);
        apply(w.upcast_ref(), was, &|o| o.mode = m.clone())
    }));
    let scales = [("100%", 1.0), ("125%", 1.25), ("150%", 1.5), ("175%", 1.75), ("200%", 2.0)];
    let at = move |scale: f64| scales.iter().position(|s| (s.1 - scale).abs() < 0.01).unwrap_or(0);
    let now = at(state.borrow().scale);
    let scale = choice(&scales, now, glib::clone!(#[strong] apply, #[strong] state, move |w, s| { let was = at(state.borrow().scale); apply(w.upcast_ref(), was, &|o| o.scale = s) }));
    let b = vbox!(8; label(&format!("{name} · {} {}", o["make"].as_str().unwrap_or_default(), o["model"].as_str().unwrap_or_default()), &["label", "muted"]), row("Resolution and refresh rate", "", &mode), row("Scale", "", &scale));
    if count > 1 {
        let spin = |v: i32| { let s = gtk::SpinButton::with_range(-16384.0, 16384.0, 10.0); s.set_value(v as f64); s };
        let (x, y, set) = (spin(state.borrow().x), spin(state.borrow().y), button("Move", &[]));
        set.connect_clicked(glib::clone!(#[weak] x, #[weak] y, move |w| { let (x, y) = (x.value_as_int(), y.value_as_int()); apply(w.upcast_ref(), 0, &|o| { o.x = x; o.y = y; }); }));
        b.append(&row("Position", "Left and top edge on the shared desktop, in pixels", &hbox!(8; x, y, set)));
    }
    b
}

// ---- Input ----

/// (code, description) of every layout in the XKB rules.
fn layouts() -> Vec<(String, String)> {
    let text = std::fs::read_to_string("/usr/share/X11/xkb/rules/base.lst").unwrap_or_default();
    let mut v: Vec<(String, String)> = text.lines().skip_while(|l| *l != "! layout").skip(1).take_while(|l| !l.starts_with('!')).filter_map(|l| l.trim().split_once(char::is_whitespace)).map(|(a, b)| (a.into(), b.trim().into())).collect();
    v.sort_by(|a, b| a.1.cmp(&b.1));
    v
}

pub fn input() -> gtk::Widget {
    let c = config();
    let all = layouts();
    let options: Vec<(&str, String)> = all.iter().map(|l| (l.1.as_str(), l.0.clone())).collect();
    let layout = choice(&options, all.iter().position(|l| l.0 == c.input.layout).unwrap_or(0), |w, v| save(w, |c| c.input.layout = v));
    layout.set_enable_search(true);
    layout.set_expression(Some(gtk::PropertyExpression::new(gtk::StringObject::static_type(), gtk::Expression::NONE, "string")));
    let maps = [("Windows style", Keymap::Windows), ("macOS style", Keymap::Macos)];
    let map = choice(&maps, (c.session.keymap == Keymap::Macos) as usize, |w, v| save(w, |c| c.session.keymap = v));
    let rate = slider(1.0, 60.0, 1.0, c.input.repeat_rate as f64, |w, v| save(w, |c| c.input.repeat_rate = v as u32));
    let delay = slider(100.0, 1500.0, 50.0, c.input.repeat_delay as f64, |w, v| save(w, |c| c.input.repeat_delay = v as u32));
    let speed = slider(-1.0, 1.0, 0.05, c.input.pointer_speed, |w, v| save(w, |c| c.input.pointer_speed = v));
    let switch = |on: bool, set: fn(&mut breteus_config::Config, bool)| { let s = gtk::Switch::builder().active(on).build(); s.connect_active_notify(move |s| { let on = s.is_active(); save(s, |c| set(c, on)) }); s };
    vbox!(8; heading("Keyboard"), row("Layout", "New layouts apply the next time you log in", &layout), row("Shortcuts", "macOS style adds Super+Q, Super+W, Super+M and Super+Tab", &map), row("Repeat rate", "Characters per second", &rate), row("Repeat delay", "Milliseconds", &delay),
        heading("Mouse and touchpad"), row("Pointer speed", "", &speed), row("Natural scrolling", "Content follows your fingers", &switch(c.input.natural_scroll, |c, v| c.input.natural_scroll = v)), row("Tap to click", "", &switch(c.input.tap_to_click, |c, v| c.input.tap_to_click = v))).upcast()
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_pipewire_dump() {
        let v = serde_json::json!([
            { "id": 40, "type": "PipeWire:Interface:Node", "info": { "props": { "media.class": "Audio/Sink", "node.name": "a", "node.description": "Speakers" }, "params": { "Props": [ { "channelVolumes": [0.125, 0.125], "mute": true } ] } } },
            { "id": 41, "type": "PipeWire:Interface:Node", "info": { "props": { "media.class": "Video/Source" } } },
            { "id": 2, "type": "PipeWire:Interface:Metadata", "metadata": [ { "key": "default.audio.sink", "value": { "name": "a" } } ] }
        ]);
        let n = super::parse_nodes(&v);
        assert_eq!(n.len(), 1);
        assert!((n[0].volume - 0.5).abs() < 1e-9 && n[0].mute && n[0].default && n[0].name == "Speakers");
    }
}
