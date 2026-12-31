//! System dialogs: command-line prompts, the polkit password agent and the file-chooser portal.
mod agent;
mod portal;

use breteus_ui::{gtk::{gio, glib, prelude::*}, *};
use std::{cell::Cell, rc::Rc};

fn main() -> glib::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    // The file chooser is an ordinary window with a title bar; the compositor leaves that away for the dialogs, which draw their own.
    let app = application(if args[..] == ["--portal"] { "org.breteus.FileChooser" } else { "org.breteus.Dialog" }, gio::ApplicationFlags::NON_UNIQUE);
    let code = Rc::new(Cell::new(1u8));
    match args[..] {
        ["--agent"] => agent::run(&app),
        ["--portal"] => portal::run(&app),
        [kind @ ("--info" | "--error" | "--question"), heading, body] => {
            let (heading, body, kind, code) = (heading.to_string(), body.to_string(), kind.to_string(), code.clone());
            app.connect_activate(move |_| {
                let buttons: &[(&str, &str)] = if kind == "--question" { &[("Cancel", ""), ("Continue", "suggested")] } else { &[("OK", "suggested")] };
                let (title, code) = (match kind.as_str() { "--error" => "Error", "--question" => "Confirm", _ => "Breteus" }, code.clone());
                let last = buttons.len() - 1;
                dialog(None, title, &heading, &body, None, buttons, move |i| code.set((i != Some(last)) as u8));
            });
        }
        _ => {
            eprintln!("usage: breteus-dialog --info|--error|--question HEADING BODY | --agent | --portal");
            return glib::ExitCode::from(2);
        }
    }
    let status = app.run_with_args(&[""; 0]);
    if args.first().is_some_and(|a| ["--agent", "--portal"].contains(a)) { status } else { glib::ExitCode::from(code.get()) }
}
