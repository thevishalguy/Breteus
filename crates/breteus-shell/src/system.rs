//! Live system state for the panels, and the helper processes the session keeps running.
use breteus_config::{Config, Position};
use breteus_ui::{gtk::gio, *};
use std::{cell::RefCell, fs, rc::Rc};

#[derive(Clone, Default, PartialEq)]
pub struct Network { pub kind: String, pub name: String }

/// First connected device, as NetworkManager reports it.
pub fn network() -> Network {
    let out = breteus_ui::run(&["nmcli", "-t", "-e", "no", "-f", "TYPE,STATE,CONNECTION", "device"]).unwrap_or_default();
    out.lines().map(|l| l.splitn(3, ':').collect::<Vec<_>>())
        .find(|f| f.len() == 3 && f[1] == "connected" && ["wifi", "ethernet"].contains(&f[0]))
        .map(|f| Network { kind: f[0].into(), name: f[2].into() }).unwrap_or_default()
}

pub struct Battery { pub percent: u32, pub charging: bool }
pub fn battery() -> Option<Battery> {
    fs::read_dir("/sys/class/power_supply").ok()?.flatten().find_map(|e| {
        let read = |f: &str| fs::read_to_string(e.path().join(f)).map(|s| s.trim().to_string()).ok();
        (read("type")? == "Battery" && read("scope").as_deref() != Some("Device"))
            .then(|| Some(Battery { percent: read("capacity")?.parse().ok()?, charging: read("status")? != "Discharging" }))?
    })
}

/// (level 0–1, muted) of the default output.
pub fn volume() -> Option<(f64, bool)> {
    let out = breteus_ui::run(&["wpctl", "get-volume", "@DEFAULT_AUDIO_SINK@"]).ok()?;
    Some((out.split_whitespace().nth(1)?.parse().ok()?, out.contains("MUTED")))
}
pub fn brightness() -> Option<f64> {
    let _ = fs::read_dir("/sys/class/backlight").ok()?.next()?;
    let out = breteus_ui::run(&["brightnessctl", "-m", "-c", "backlight"]).ok()?;
    out.split(',').nth(3)?.trim_end_matches('%').parse::<f64>().ok().map(|p| p / 100.0)
}

/// One long-running helper, restarted whenever its arguments change.
#[derive(Default)]
struct Keeper(RefCell<(Vec<String>, Option<gio::Subprocess>)>);
impl Keeper {
    fn set(&self, argv: Vec<String>) {
        let mut slot = self.0.borrow_mut();
        if slot.0 == argv { return; }
        if let Some(old) = slot.1.take() { old.send_signal(15); }
        if !argv.is_empty() {
            let args: Vec<&std::ffi::OsStr> = argv.iter().map(std::ffi::OsStr::new).collect();
            match gio::Subprocess::newv(&args, gio::SubprocessFlags::NONE) {
                Ok(p) => { p.wait_async(gio::Cancellable::NONE, |_| {}); slot.1 = Some(p); }
                Err(e) => eprintln!("cannot start {}: {e}", argv[0]),
            }
        }
        slot.0 = argv;
    }
}

/// Push settings to the compositor, idle lock, night light, displays and login screen as they change.
pub fn apply_settings() {
    let (idle, night) = (Keeper::default(), crate::night::Night::new());
    let last: Rc<RefCell<Option<Config>>> = Rc::default();
    on_config(move |c| {
        let s = |t: &str| t.to_string();
        // Returning before the lock covers the screen would let the machine sleep unlocked.
        let mut argv = vec![s("swayidle"), s("-w"), s("before-sleep"), s("breteus-greeter --lock & sleep 1"), s("lock"), s("breteus-greeter --lock &")];
        if c.session.lock_after_minutes > 0 {
            argv.extend([s("timeout"), (c.session.lock_after_minutes * 60).to_string(), s("breteus-greeter --lock &")]);
        }
        idle.set(argv);
        night.set(c.display.night_light.then_some(c.display.night_temperature));

        let old = last.replace(Some(c.clone()));
        let changed = |f: fn(&Config) -> String| old.as_ref().is_none_or(|o| f(o) != f(c));
        if old.is_some() && changed(|c| format!("{:?}{:?}{}{}", c.input, c.session.keymap, c.appearance.accent, c.session.workspaces)) { launch(&["breteus-compositor", "--reload"]); }
        if changed(|c| format!("{}{}", c.appearance.accent, c.appearance.wallpaper)) {
            let request = breteus_ipc::Request::SetLoginTheme { accent: c.appearance.accent.clone(), wallpaper: breteus_config::still(&c.appearance.wallpaper).to_string_lossy().into() };
            daemon(request, |_| {}, |r| if let Err(e) = r { eprintln!("login theme: {e}") });
        }
        if changed(|c| format!("{:?}", c.display.outputs)) {
            for o in &c.display.outputs {
                launch(&["wlr-randr", "--output", &o.name, "--mode", &o.mode, "--scale", &o.scale.to_string(), "--pos", &format!("{},{}", o.x, o.y)]);
            }
        }
    });
}

pub fn vertical(p: Position) -> bool { matches!(p, Position::Left | Position::Right) }
