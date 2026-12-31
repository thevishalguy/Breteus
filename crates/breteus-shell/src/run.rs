//! The Run box (Super+R): apps, commands, folders, web addresses, and the names Windows uses for its tools.
use crate::start;
use breteus_ui::{gtk, gtk::{gio, glib, prelude::*}, *};
use std::{cell::RefCell, path::{Path, PathBuf}};

const NAMES: [(&str, &str); 32] = [("cmd", "breteus-terminal"), ("powershell", "breteus-terminal"), ("pwsh", "breteus-terminal"), ("wt", "breteus-terminal"), ("explorer", "breteus-files"),
    ("notepad", "breteus-notepad"), ("calc", "breteus-calculator"), ("write", "breteus-notepad"), ("wordpad", "breteus-notepad"), ("taskmgr", "breteus-taskmgr"), ("resmon", "breteus-taskmgr"), ("perfmon", "breteus-taskmgr"), ("services.msc", "breteus-taskmgr"),
    ("chrome", "google-chrome-stable"), ("msedge", "google-chrome-stable"), ("iexplore", "google-chrome-stable"), ("diskmgmt.msc", "breteus-files computer:///"), ("control", "breteus-settings"),
    ("msconfig", "breteus-settings --page apps"), ("appwiz.cpl", "breteus-settings --page apps"), ("ncpa.cpl", "breteus-settings --page network"), ("desk.cpl", "breteus-settings --page displays"),
    ("timedate.cpl", "breteus-settings --page time"), ("mmsys.cpl", "breteus-settings --page sound"), ("main.cpl", "breteus-settings --page input"), ("firewall.cpl", "breteus-settings --page firewall"),
    ("wf.msc", "breteus-settings --page firewall"), ("netplwiz", "breteus-settings --page users"), ("regedit", "breteus-settings --page advanced"), ("winver", "breteus-settings --page about"),
    ("msinfo32", "breteus-settings --page about"), ("dxdiag", "breteus-settings --page about")];

#[derive(Debug, PartialEq)]
enum Run { Start(Vec<String>), Open(String), Terminal(String), Unknown }

/// `gui` tells whether a program has a window of its own; everything else runs in a terminal.
fn resolve(text: &str, home: &Path, gui: impl Fn(&str) -> bool, installed: impl Fn(&str) -> bool) -> Run {
    let text = text.trim();
    let first = text.split_whitespace().next().unwrap_or_default();
    let name = first.to_lowercase();
    let rest = text[first.len()..].trim();
    if let Some((_, to)) = NAMES.iter().find(|n| n.0 == name.trim_end_matches(".exe")) {
        return Run::Start(to.split(' ').map(String::from).chain((!rest.is_empty() && !to.contains(' ')).then(|| rest.trim_matches('"').to_string())).collect());
    }
    if text.contains("://") || name.starts_with("mailto:") { return Run::Open(text.into()); }
    if name.starts_with("www.") { return Run::Open(format!("https://{text}")); }
    let path = match text.strip_prefix('~') { Some(r) => home.join(r.trim_start_matches('/')), None => PathBuf::from(text) };
    if path.is_absolute() && (path.is_dir() || path.is_file() && !installed(text)) { return Run::Open(path.to_string_lossy().into()); }
    let Ok(argv) = glib::shell_parse_argv(text) else { return Run::Unknown };
    let argv: Vec<String> = argv.iter().map(|a| a.to_string_lossy().into_owned()).collect();
    if !installed(&argv[0]) { return Run::Unknown; }
    if gui(&argv[0]) { Run::Start(argv) } else { Run::Terminal(text.into()) }
}

fn go(text: &str) {
    let apps = gio::AppInfo::all();
    let gui = |program: &str| apps.iter().any(|a| a.executable().is_some_and(|e| e.file_name() == Path::new(program).file_name()) && a.downcast_ref::<gio_unix::DesktopAppInfo>().is_none_or(|d| !d.boolean("Terminal")));
    match resolve(text, &glib::home_dir(), gui, |p| glib::find_program_in_path(p).is_some()) {
        Run::Start(argv) => launch(&argv.iter().map(String::as_str).collect::<Vec<_>>()),
        Run::Open(what) if what.contains("://") || what.starts_with("mailto:") => if let Err(e) = gio::AppInfo::launch_default_for_uri(&what, gio::AppLaunchContext::NONE) { alert(None, "No app can open this address", e.message()) },
        Run::Open(what) => start::open_path(Path::new(&what)),
        // The shell stays, so that the output can be read.
        Run::Terminal(command) => launch(&["breteus-terminal", "-e", "bash", "-c", &format!("{command}\nexec bash")]),
        Run::Unknown => {
            // An app by its name on the screen, such as "photo viewer".
            match apps.iter().find(|a| a.should_show() && a.display_name().eq_ignore_ascii_case(text.trim())) {
                Some(a) => start::launch_app(a, &[]),
                None => alert(None, &format!("Breteus cannot find “{}”", text.trim()), "Check the spelling, or press Super to search."),
            }
        }
    }
}

pub fn open() {
    thread_local!(static LAST: RefCell<String> = const { RefCell::new(String::new()) });
    let entry = gtk::Entry::builder().text(LAST.with_borrow(String::clone)).placeholder_text("App, folder, command or web address").activates_default(true).build();
    entry.update_property(&[gtk::accessible::Property::Label("Open")]);
    let read = entry.clone();
    dialog(None, "Run", "Run", "Type the name of an app, folder, command or website, and Breteus will open it.", Some(entry.upcast_ref()), &[("Cancel", ""), ("OK", "suggested")], move |i| {
        let text = read.text().to_string();
        if i == Some(1) && !text.trim().is_empty() { LAST.set(text.clone()); go(&text); }
    });
    entry.grab_focus();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn understands_what_people_type() {
        let r = |t: &str| resolve(t, Path::new("/tmp"), |p| p == "vlc", |p| ["vlc", "top", "/usr/bin/top"].contains(&p));
        let start = |a: &[&str]| Run::Start(a.iter().map(|s| s.to_string()).collect());
        assert_eq!(r("CMD.exe"), start(&["breteus-terminal"]));
        assert_eq!(r("notepad \"/tmp/a b.txt\""), start(&["breteus-notepad", "/tmp/a b.txt"]));
        assert_eq!(r("winver"), start(&["breteus-settings", "--page", "about"]));
        assert_eq!(r("www.example.com"), Run::Open("https://www.example.com".into()));
        assert_eq!(r("~"), Run::Open("/tmp/".into()));
        assert_eq!(r("vlc --loop"), start(&["vlc", "--loop"]));
        assert_eq!(r("top -d 1"), Run::Terminal("top -d 1".into()));
        assert_eq!(r("nonsense"), Run::Unknown);
        assert_eq!(r("\"open"), Run::Unknown);
    }
}
