//! What Breteus needs from a Wayland compositor. The shell and apps depend only on standard protocols
//! (layer-shell, session-lock, foreign-toplevel, ext-workspace), so replacing the backend means implementing this trait.
use breteus_config::Config;
use std::{io, path::Path};

pub enum Session<'a> {
    /// Full desktop: panels, keybindings, XWayland.
    Desktop,
    /// Run one client and exit with it.
    Kiosk(&'a str),
}

pub trait Backend {
    /// Write the backend's own configuration from Breteus settings.
    fn configure(&self, config: &Config, dir: &Path, session: &Session) -> io::Result<()>;
    /// Replace this process with the compositor. Only returns on failure.
    fn exec(&self, dir: &Path, session: &Session) -> io::Error;
    /// Make a running instance re-read its configuration.
    fn reload(&self) -> io::Result<()>;
}
