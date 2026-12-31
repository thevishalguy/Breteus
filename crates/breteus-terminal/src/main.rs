//! Terminal: real shells on a PTY (VTE), in tabs.
#![allow(deprecated)] // VTE replaced these getters with termprops; they still work and are far shorter.
mod errors;

use breteus_ui::{gtk, gtk::{gdk, gio, glib, prelude::*}, *};
use std::{ffi::OsString, path::PathBuf};
use vte::prelude::*;

const URL: &str = r#"(?:https?|ftp|file)://[^\s<>"'`{}|\\^\[\]]+[^\s<>"'`{}|\\^\[\].,;:!?)]"#;
const PCRE2_MULTILINE: u32 = 0x400;

fn main() -> glib::ExitCode {
    let app = application("org.breteus.Terminal", gio::ApplicationFlags::HANDLES_COMMAND_LINE);
    quit_shortcut(&app);
    app.connect_command_line(|app, line| {
        let args: Vec<OsString> = line.arguments().into_iter().skip(1).collect();
        let mut cwd = line.cwd();
        let mut command = Vec::new();
        let mut i = 0;
        while i < args.len() {
            match args[i].to_str() {
                Some("-e" | "--") => { command = args[i + 1..].iter().map(|a| a.to_string_lossy().into_owned()).collect(); break }
                Some("--working-directory") => { i += 1; cwd = args.get(i).map(PathBuf::from); }
                _ => { eprintln!("usage: breteus-terminal [--working-directory DIR] [-e COMMAND ARGS...]"); return glib::ExitCode::from(2) }
            }
            i += 1;
        }
        window(app, cwd, command);
        glib::ExitCode::SUCCESS
    });
    app.run()
}

fn window(app: &gtk::Application, cwd: Option<PathBuf>, command: Vec<String>) {
    let win = gtk::ApplicationWindow::builder().application(app).title("Terminal").default_width(860).default_height(520).build();
    let tabs = gtk::Notebook::builder().scrollable(true).show_border(false).build();
    let add = icon_button("add", "New tab (Ctrl+Shift+T)");
    tabs.set_action_widget(&add, gtk::PackType::End);
    win.set_child(Some(&tabs));
    add.connect_clicked(glib::clone!(#[weak] tabs, move |_| { let cwd = current_dir(&tabs); tab(&tabs, cwd, Vec::new()); }));
    tabs.connect_page_removed(glib::clone!(#[weak] win, move |tabs, _, _| if tabs.n_pages() == 0 { win.destroy() }));
    tabs.connect_switch_page(glib::clone!(#[weak] win, move |_, page, _| {
        if let Some(t) = terminal_in(page) { retitle(&win, &t); }
    }));
    win.connect_close_request(glib::clone!(#[weak] tabs, #[upgrade_or] glib::Propagation::Proceed, move |win| {
        let busy = terminals(&tabs).filter(busy).count();
        if busy == 0 { return glib::Propagation::Proceed; }
        let target = win.clone();
        confirm(Some(win.upcast_ref()), "Close this window?", &format!("{busy} running command(s) will be stopped."), "Close", move || target.destroy());
        glib::Propagation::Stop
    }));
    on_key(&win, glib::clone!(#[weak] tabs, #[upgrade_or] false, move |_, key, mods| shortcut(&tabs, key, mods)));
    tab(&tabs, cwd, command);
    win.present();
}

fn terminals(tabs: &gtk::Notebook) -> impl Iterator<Item = vte::Terminal> + use<> {
    let tabs = tabs.clone();
    (0..tabs.n_pages()).filter_map(move |i| terminal_in(&tabs.nth_page(Some(i))?))
}
fn terminal_in(page: &gtk::Widget) -> Option<vte::Terminal> { page.downcast_ref::<gtk::ScrolledWindow>()?.child().and_downcast() }
fn current(tabs: &gtk::Notebook) -> Option<vte::Terminal> { terminal_in(&tabs.nth_page(tabs.current_page())?) }
fn current_dir(tabs: &gtk::Notebook) -> Option<PathBuf> { gio::File::for_uri(&current(tabs)?.current_directory_uri()?).path() }

/// A foreground process other than the shell owns the terminal.
fn busy(t: &vte::Terminal) -> bool {
    let shell = unsafe { t.data::<glib::Pid>("pid") }.map(|p| unsafe { p.as_ref().0 });
    let Some(shell) = shell else { return false };
    let stat = std::fs::read_to_string(format!("/proc/{shell}/stat")).unwrap_or_default();
    // Fields after the name: state ppid pgrp session tty tpgid.
    let fields: Vec<&str> = stat.rsplit_once(") ").map(|s| s.1.split(' ').collect()).unwrap_or_default();
    fields.len() > 5 && fields[2] != fields[5]
}

fn retitle(win: &gtk::ApplicationWindow, t: &vte::Terminal) {
    win.set_title(Some(&t.window_title().filter(|s| !s.is_empty()).unwrap_or_else(|| "Terminal".into())));
}

fn shortcut(tabs: &gtk::Notebook, key: gdk::Key, mods: gdk::ModifierType) -> bool {
    use gdk::{Key, ModifierType as M};
    let mods = mods & (M::CONTROL_MASK | M::SHIFT_MASK | M::ALT_MASK);
    let Some(t) = current(tabs) else { return false };
    let ctrl_shift = mods == M::CONTROL_MASK | M::SHIFT_MASK;
    let ctrl = mods.contains(M::CONTROL_MASK) && !mods.contains(M::ALT_MASK);
    match key {
        // As in Windows Terminal: Ctrl+C copies when text is selected and interrupts otherwise.
        Key::c if mods == M::CONTROL_MASK && t.has_selection() => copy(&t),
        Key::Insert | Key::KP_Insert if mods == M::CONTROL_MASK => copy(&t),
        Key::C | Key::c if ctrl_shift => copy(&t),
        Key::v if mods == M::CONTROL_MASK => t.paste_clipboard(),
        Key::Insert | Key::KP_Insert if mods == M::SHIFT_MASK => t.paste_clipboard(),
        Key::V | Key::v if ctrl_shift => t.paste_clipboard(),
        Key::A | Key::a if ctrl_shift => t.select_all(),
        Key::T | Key::t if ctrl_shift => tab(tabs, current_dir(tabs), Vec::new()),
        Key::W | Key::w if ctrl_shift => close(tabs, &t),
        Key::plus | Key::equal | Key::KP_Add if ctrl => t.set_font_scale((t.font_scale() * 1.1).min(4.0)),
        Key::minus | Key::KP_Subtract if ctrl => t.set_font_scale((t.font_scale() / 1.1).max(0.4)),
        Key::_0 | Key::KP_0 if mods == M::CONTROL_MASK => t.set_font_scale(1.0),
        Key::Page_Down if mods == M::CONTROL_MASK => tabs.next_page(),
        Key::Page_Up if mods == M::CONTROL_MASK => tabs.prev_page(),
        _ => return false,
    }
    true
}

fn copy(t: &vte::Terminal) {
    // An empty copy would wipe the clipboard.
    if t.has_selection() { t.copy_clipboard_format(vte::Format::Text); t.unselect_all(); }
}

/// Paths of dropped files, ready to be used in a command.
fn quoted(files: &[PathBuf]) -> String { files.iter().map(|p| glib::shell_quote(p).to_string_lossy().into_owned() + " ").collect() }

fn close(tabs: &gtk::Notebook, t: &vte::Terminal) {
    let remove = glib::clone!(#[weak] tabs, #[weak] t, move || if let Some(p) = t.parent() { tabs.remove_page(tabs.page_num(&p)); });
    if busy(t) { confirm(window_of(tabs).as_ref(), "Close this tab?", "A command is still running in it.", "Close", remove) } else { remove() }
}

fn tab(tabs: &gtk::Notebook, cwd: Option<PathBuf>, command: Vec<String>) {
    let t = vte::Terminal::builder().scrollback_lines(10_000).allow_hyperlink(true).scroll_on_keystroke(true).scroll_on_output(false)
        .cursor_blink_mode(vte::CursorBlinkMode::On).hexpand(true).vexpand(true).build();
    for m in [gtk::Widget::set_margin_top, gtk::Widget::set_margin_bottom, gtk::Widget::set_margin_start, gtk::Widget::set_margin_end] { m(t.upcast_ref(), 8); }
    let weak = t.downgrade();
    on_config(move |c| {
        let Some(t) = weak.upgrade() else { return };
        let color = |hex: &str| gdk::RGBA::parse(hex).unwrap_or(gdk::RGBA::BLACK);
        let palette: Vec<gdk::RGBA> = breteus_theme::ANSI.iter().map(|c| color(c)).collect();
        // Output is green. The shell prints commands in white and errors.rs prints stderr in red.
        t.set_colors(Some(&color(breteus_theme::SUCCESS)), Some(&color(breteus_theme::PRIMARY)), &palette.iter().collect::<Vec<_>>());
        let (accent, ink) = (color(&c.appearance.accent), color(breteus_theme::on_accent(&c.appearance.accent)));
        t.set_color_cursor(Some(&accent));
        t.set_color_cursor_foreground(Some(&ink));
        t.set_color_highlight(Some(&accent));
        t.set_color_highlight_foreground(Some(&ink));
        t.set_font(Some(&gtk::pango::FontDescription::from_string(&format!("{} {}", c.appearance.mono_font, 10.0 * c.appearance.text_scale))));
    });
    if let Ok(regex) = vte::Regex::for_match(URL, PCRE2_MULTILINE) {
        let tag = t.match_add_regex(&regex, 0);
        t.match_set_cursor_name(tag, "pointer");
    }
    let click = gtk::GestureClick::builder().button(1).build();
    click.connect_released(glib::clone!(#[weak] t, move |g, _, x, y| {
        if !g.current_event_state().contains(gdk::ModifierType::CONTROL_MASK) { return; }
        if let Some(url) = t.check_hyperlink_at(x, y).or_else(|| t.check_match_at(x, y).0) {
            gtk::UriLauncher::new(&url).launch(window_of(&t).as_ref(), gio::Cancellable::NONE, |r| if let Err(e) = r { eprintln!("{e}") });
        }
    }));
    t.add_controller(click);
    let drop = gtk::DropTarget::new(glib::Type::INVALID, gdk::DragAction::COPY);
    drop.set_types(&[gdk::FileList::static_type(), String::static_type()]);
    drop.connect_drop(glib::clone!(#[weak] t, #[upgrade_or] false, move |_, value, _, _| {
        let text = value.get::<gdk::FileList>().map(|l| quoted(&l.files().iter().filter_map(|f| f.path()).collect::<Vec<_>>())).or_else(|_| value.get::<String>()).unwrap_or_default();
        t.paste_text(&text);
        t.grab_focus();
        true
    }));
    t.add_controller(drop);
    let wheel = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::VERTICAL | gtk::EventControllerScrollFlags::DISCRETE);
    wheel.set_propagation_phase(gtk::PropagationPhase::Capture);
    wheel.connect_scroll(glib::clone!(#[weak] t, #[upgrade_or] glib::Propagation::Proceed, move |w, _, dy| {
        if !w.current_event_state().contains(gdk::ModifierType::CONTROL_MASK) { return glib::Propagation::Proceed; }
        t.set_font_scale((t.font_scale() * if dy < 0.0 { 1.1 } else { 1.0 / 1.1 }).clamp(0.4, 4.0));
        glib::Propagation::Stop
    }));
    t.add_controller(wheel);
    context_menu(&t);

    let title = ellipsized("shell", &[]);
    title.set_width_chars(14);
    let x = icon_button("close", "Close tab");
    x.add_css_class("flat");
    x.connect_clicked(glib::clone!(#[weak] tabs, #[weak] t, move |_| close(&tabs, &t)));
    let page = gtk::ScrolledWindow::builder().child(&t).hscrollbar_policy(gtk::PolicyType::Never).build();
    let n = tabs.append_page(&page, Some(&hbox!(4; title, x)));
    tabs.set_tab_reorderable(&page, true);
    let middle = gtk::GestureClick::builder().button(2).build();
    middle.connect_pressed(glib::clone!(#[weak] tabs, #[weak] t, move |_, _, _, _| close(&tabs, &t)));
    title.add_controller(middle);
    tabs.set_current_page(Some(n));

    t.connect_window_title_changed(glib::clone!(#[weak] title, #[weak] tabs, move |t| {
        title.set_text(&t.window_title().unwrap_or_default());
        if current(&tabs).as_ref() == Some(t) && let Some(w) = window_of(&tabs).and_downcast() { retitle(&w, t); }
    }));
    t.connect_child_exited(glib::clone!(#[weak] tabs, #[weak] page, move |_, _| tabs.remove_page(tabs.page_num(&page))));

    let shell = config().session.terminal_shell.clone();
    let mut env = vec!["COLORTERM=truecolor".to_string(), "TERM_PROGRAM=breteus-terminal".into()];
    // A single command shows its errors like everything else; colouring them needs the shell's help.
    if command.is_empty() { match errors::attach(&t) { Ok(path) => env.push(format!("BRETEUS_STDERR={path}")), Err(e) => eprintln!("errors will not be coloured: {e}") } }
    let argv: Vec<&str> = if command.is_empty() { vec![&shell] } else { command.iter().map(String::as_str).collect() };
    let cwd = cwd.unwrap_or_else(glib::home_dir);
    t.spawn_async(vte::PtyFlags::DEFAULT, cwd.to_str(), &argv, &env.iter().map(String::as_str).collect::<Vec<_>>(),
        glib::SpawnFlags::SEARCH_PATH, || {}, -1, gio::Cancellable::NONE, glib::clone!(#[weak] t, move |r| match r {
            Ok(pid) => unsafe { t.set_data("pid", pid) },
            Err(e) => t.feed(format!("Cannot start the shell: {e}\r\n").as_bytes()),
        }));
    t.grab_focus();
}

fn context_menu(t: &vte::Terminal) {
    let menu = gio::Menu::new();
    for (l, a) in [("Copy", "term.copy"), ("Paste", "term.paste"), ("Select all", "term.all"), ("Clear", "term.clear")] { menu.append(Some(l), Some(a)); }
    let group = gio::SimpleActionGroup::new();
    let add = |name: &str, f: fn(&vte::Terminal)| {
        let a = gio::SimpleAction::new(name, None);
        a.connect_activate(glib::clone!(#[weak] t, move |_, _| f(&t)));
        group.add_action(&a);
    };
    add("copy", copy);
    add("paste", |t| t.paste_clipboard());
    add("all", |t| t.select_all());
    add("clear", |t| t.reset(true, true));
    t.insert_action_group("term", Some(&group));
    t.set_context_menu_model(Some(&menu));
}

#[cfg(test)]
mod tests {
    #[test]
    fn dropped_files_are_quoted() { assert_eq!(super::quoted(&["/tmp/a b".into(), "/tmp/c".into()]), "'/tmp/a b' '/tmp/c' "); }
}
