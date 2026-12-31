//! Settings shared by every Breteus component. `/etc/breteus/theme.toml` is overlaid by the user's file.
use serde::{Deserialize, Serialize};
use std::{env, fs, io, path::{Path, PathBuf}};

pub const SYSTEM_FILE: &str = "/etc/breteus/theme.toml";
/// As many as there are number keys to reach them.
pub const MAX_WORKSPACES: u32 = 9;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub appearance: Appearance,
    pub taskbar: Taskbar,
    pub start: Start,
    pub home: Home,
    pub session: Session,
    pub input: Input,
    pub display: Display,
    pub game_bar: GameBar,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Appearance {
    pub accent: String,
    pub wallpaper: String,
    pub wallpaper_fit: Fit,
    /// Darkness of the layer over the wallpaper, 0.0–1.0.
    pub scrim: f64,
    pub ui_font: String,
    pub mono_font: String,
    pub text_scale: f64,
    pub animations: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Fit { Fill, Fit, Center, Span }

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Taskbar {
    pub position: Position,
    pub autohide: bool,
    pub opacity: f64,
    /// Desktop file ids.
    pub pinned: Vec<String>,
}

/// Large cards at the top of the Start menu.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Start { pub pinned: Vec<String> }

/// Cards on the desktop background.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Home { pub pinned: Vec<String> }

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Position { Bottom, Top, Left, Right }

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Session {
    /// Minutes of inactivity before the lock screen; 0 disables it.
    pub lock_after_minutes: u32,
    pub keymap: Keymap,
    pub terminal_shell: String,
    pub workspaces: u32,
    pub do_not_disturb: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Keymap { Windows, Macos }

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Input {
    pub layout: String,
    pub repeat_rate: u32,
    pub repeat_delay: u32,
    pub pointer_speed: f64,
    pub natural_scroll: bool,
    pub tap_to_click: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Display {
    pub night_light: bool,
    pub night_temperature: u32,
    pub outputs: Vec<Output>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Output {
    pub name: String,
    /// `WIDTHxHEIGHT@REFRESHHz`, as wlr-randr accepts it.
    pub mode: String,
    pub scale: f64,
    pub x: i32,
    pub y: i32,
}

/// What a screen recording contains.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct GameBar { pub sound: bool, pub microphone: bool, pub pointer: bool, pub frame_rate: u32 }

impl Default for Appearance {
    fn default() -> Self {
        Self {
            accent: "#F59E0B".into(),
            wallpaper: "/usr/share/backgrounds/breteus/concrete.png".into(),
            wallpaper_fit: Fit::Fill,
            scrim: 0.7,
            ui_font: "Work Sans".into(),
            mono_font: "Source Code Pro".into(),
            text_scale: 1.0,
            animations: true,
        }
    }
}
fn ids(names: &[&str]) -> Vec<String> { names.iter().map(|n| format!("{n}.desktop")).collect() }
const CORE: [&str; 6] = ["org.breteus.Files", "chromium-browser", "org.breteus.Terminal", "org.breteus.Notepad", "org.breteus.TaskManager", "org.breteus.Settings"];
impl Default for Taskbar {
    fn default() -> Self { Self { position: Position::Bottom, autohide: false, opacity: 1.0, pinned: ids(&CORE) } }
}
impl Default for Start {
    fn default() -> Self { Self { pinned: ids(&CORE) } }
}
impl Default for Home {
    fn default() -> Self { Self { pinned: ids(&["org.breteus.Files", "chromium-browser", "vlc"]) } }
}
impl Default for Session {
    fn default() -> Self {
        Self { lock_after_minutes: 10, keymap: Keymap::Windows, terminal_shell: "/bin/bash".into(), workspaces: 4, do_not_disturb: false }
    }
}
impl Default for Input {
    fn default() -> Self {
        Self { layout: "us".into(), repeat_rate: 25, repeat_delay: 600, pointer_speed: 0.0, natural_scroll: false, tap_to_click: true }
    }
}
impl Default for Display {
    fn default() -> Self { Self { night_light: false, night_temperature: 4000, outputs: Vec::new() } }
}

impl Default for GameBar {
    fn default() -> Self { Self { sound: true, microphone: false, pointer: true, frame_rate: 30 } }
}

impl Config {
    pub fn user_file() -> PathBuf {
        let base = env::var_os("XDG_CONFIG_HOME").map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(env::var_os("HOME").unwrap_or_default()).join(".config"));
        base.join("breteus/theme.toml")
    }

    /// System file overlaid by the user file. A broken file is reported and skipped so the desktop still starts.
    pub fn load() -> Self {
        let mut merged = toml::Table::new();
        for path in [PathBuf::from(SYSTEM_FILE), Self::user_file()] {
            let Ok(text) = fs::read_to_string(&path) else { continue };
            match Self::parse(&text).and_then(|_| text.parse::<toml::Table>().map_err(|e| e.to_string())) {
                Ok(table) => merge(&mut merged, table),
                Err(e) => eprintln!("breteus-config: ignoring {}: {e}", path.display()),
            }
        }
        merged.try_into().unwrap_or_default()
    }

    pub fn parse(text: &str) -> Result<Self, String> {
        let config: Self = toml::from_str(text).map_err(|e| e.to_string())?;
        config.validate()?;
        Ok(config)
    }

    pub fn validate(&self) -> Result<(), String> {
        let a = &self.appearance;
        let i = &self.input;
        let check = |ok: bool, msg: &str| if ok { Ok(()) } else { Err(msg.to_string()) };
        check(parse_hex(&a.accent).is_some(), "appearance.accent must be #RRGGBB")?;
        check((0.0..=1.0).contains(&a.scrim), "appearance.scrim must be 0.0 to 1.0")?;
        check((0.75..=2.0).contains(&a.text_scale), "appearance.text_scale must be 0.75 to 2.0")?;
        // These two are written into CSS.
        for f in [&a.ui_font, &a.mono_font] {
            check(!f.is_empty() && f.chars().all(|c| c.is_alphanumeric() || " -_".contains(c)), "font names may only use letters, digits, spaces, - and _")?;
        }
        check((0.3..=1.0).contains(&self.taskbar.opacity), "taskbar.opacity must be 0.3 to 1.0")?;
        // Written into the compositor's XML and environment files.
        check(!i.layout.is_empty() && i.layout.chars().all(|c| c.is_ascii_alphanumeric() || ",_-()".contains(c)), "input.layout is not a valid XKB layout")?;
        check((1..=100).contains(&i.repeat_rate), "input.repeat_rate must be 1 to 100")?;
        check((100..=2000).contains(&i.repeat_delay), "input.repeat_delay must be 100 to 2000")?;
        check((-1.0..=1.0).contains(&i.pointer_speed), "input.pointer_speed must be -1.0 to 1.0")?;
        check((1000..=6500).contains(&self.display.night_temperature), "display.night_temperature must be 1000 to 6500")?;
        check([30, 60].contains(&self.game_bar.frame_rate), "game_bar.frame_rate must be 30 or 60")?;
        for o in &self.display.outputs {
            check((0.5..=4.0).contains(&o.scale), "display.outputs.scale must be 0.5 to 4.0")?;
        }
        check((1..=MAX_WORKSPACES).contains(&self.session.workspaces), "session.workspaces must be 1 to 9")?;
        check(["/bin/bash", "/usr/bin/zsh"].contains(&self.session.terminal_shell.as_str()), "session.terminal_shell must be /bin/bash or /usr/bin/zsh")
    }

    pub fn to_toml(&self) -> String { toml::to_string_pretty(self).expect("config always serialises") }

    pub fn save(&self) -> io::Result<()> {
        self.validate().map_err(io::Error::other)?;
        write_atomic(&Self::user_file(), self.to_toml().as_bytes())
    }

    /// Load, change, validate and save in one step.
    pub fn update(change: impl FnOnce(&mut Self)) -> io::Result<Self> {
        let mut config = Self::load();
        change(&mut config);
        config.save()?;
        Ok(config)
    }
}

/// Replace a file so that readers and crashes never see it half written.
pub fn write_atomic(path: &Path, data: &[u8]) -> io::Result<()> {
    let dir = path.parent().ok_or_else(|| io::Error::other("path has no parent"))?;
    fs::create_dir_all(dir)?;
    let tmp = dir.join(format!(".{}.{}.tmp", path.file_name().unwrap_or_default().to_string_lossy(), std::process::id()));
    let result = (|| {
        let mut f = fs::File::create(&tmp)?;
        io::Write::write_all(&mut f, data)?;
        f.sync_all()?;
        if let Ok(meta) = fs::metadata(path) { fs::set_permissions(&tmp, meta.permissions())?; }
        fs::rename(&tmp, path)
    })();
    if result.is_err() { let _ = fs::remove_file(&tmp); }
    result
}

/// The picture that stands for a video wallpaper where nothing should move: the login and lock screens, and previews.
pub fn still(wallpaper: &str) -> PathBuf {
    let path = Path::new(wallpaper);
    if !is_video(wallpaper) { return path.into(); }
    path.with_file_name(format!(".{}.jpg", path.file_stem().unwrap_or_default().to_string_lossy()))
}
/// Settings converts every video wallpaper to this kind.
pub fn is_video(wallpaper: &str) -> bool { wallpaper.ends_with(".webm") }

pub fn parse_hex(s: &str) -> Option<[u8; 3]> {
    let h = s.strip_prefix('#').filter(|h| h.len() == 6 && h.is_ascii())?;
    let c = |i| u8::from_str_radix(&h[i..i + 2], 16).ok();
    Some([c(0)?, c(2)?, c(4)?])
}

fn merge(base: &mut toml::Table, over: toml::Table) {
    for (key, value) in over {
        match (base.get_mut(&key), value) {
            (Some(toml::Value::Table(b)), toml::Value::Table(o)) => merge(b, o),
            (_, value) => { base.insert(key, value); }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_partial_files() {
        let c = Config::default();
        assert_eq!(Config::parse(&c.to_toml()).unwrap(), c);
        let partial = Config::parse("[appearance]\naccent = \"#38BDF8\"").unwrap();
        assert_eq!(partial.appearance.accent, "#38BDF8");
        assert_eq!(partial.taskbar, c.taskbar);
    }

    #[test]
    fn rejects_bad_values() {
        for bad in ["[appearance]\naccent = \"red\"", "[appearance]\nui_font = \"x; } *{\"", "[input]\nlayout = \"us\\\"/>\"",
            "[input]\nrepeat_rate = 0", "[nope]\na = 1", "[session]\nterminal_shell = \"/tmp/x\""] {
            assert!(Config::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn videos_have_a_still() {
        assert_eq!(still("/a/sea.png"), PathBuf::from("/a/sea.png"));
        assert_eq!(still("/a/sea.b.webm"), PathBuf::from("/a/.sea.b.jpg"));
    }

    #[test]
    fn user_values_win() {
        let mut base: toml::Table = "[a]\nx = 1\ny = 2".parse().unwrap();
        merge(&mut base, "[a]\nx = 9".parse().unwrap());
        assert_eq!(base, "[a]\nx = 9\ny = 2".parse().unwrap());
    }

    #[test]
    fn shipped_defaults_match_the_code() {
        assert_eq!(Config::parse(include_str!("../../../rootfs-overlay/etc/breteus/theme.toml")).unwrap(), Config::default());
    }
}
