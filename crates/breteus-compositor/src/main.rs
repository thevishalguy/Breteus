//! Session entry point: configures and runs the Wayland compositor for the desktop and the login screen.
mod labwc;

use breteus_compositor_iface::{Backend, Session};
use breteus_config::Config;
use std::{env, fs, path::PathBuf, process::exit};

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let runtime = PathBuf::from(env::var_os("XDG_RUNTIME_DIR").unwrap_or_else(|| "/tmp".into()));
    let dir = runtime.join("breteus-compositor");
    let backend = labwc::Labwc;
    let result = match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [] | ["--desktop"] => start(&backend, &dir, Session::Desktop),
        ["--kiosk", command] => start(&backend, &dir, Session::Kiosk(command)),
        ["--reload"] => backend.configure(&Config::load(), &dir, &Session::Desktop).and_then(|_| backend.reload()),
        _ => { eprintln!("usage: breteus-compositor [--desktop | --kiosk COMMAND | --reload]"); exit(2) }
    };
    if let Err(e) = result { eprintln!("breteus-compositor: {e}"); exit(1) }
}

fn start(backend: &impl Backend, dir: &std::path::Path, session: Session) -> std::io::Result<()> {
    fs::create_dir_all(dir)?;
    backend.configure(&Config::load(), dir, &session)?;
    Err(backend.exec(dir, &session))
}
