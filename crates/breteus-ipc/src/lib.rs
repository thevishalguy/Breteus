//! JSON-lines protocol between desktop processes and the root daemon.
pub mod firewall;
pub mod sample;
use serde::{Deserialize, Serialize};
use std::{io::{self, BufRead, BufReader, Read, Write}, os::unix::net::UnixStream};

pub const SOCKET: &str = "/run/breteus/daemon.sock";
/// Present on the live image until its user has chosen a password.
pub const NEEDS_PASSWORD: &str = "/run/breteus/needs-password";
pub const MAX_REQUEST: u64 = 64 * 1024;

/// Written by the daemon, one JSON line per point, so that Task Manager can show the time before it was opened.
pub const HISTORY: &str = "/run/breteus/history.jsonl";
pub const HISTORY_STEP: i64 = 10;
pub const HISTORY_SPAN: i64 = 30 * 60;
const TOP: usize = 5;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Point {
    /// Unix seconds.
    pub time: i64, pub cpu: f32, pub mem_used: u64, pub mem_total: u64, pub swap_used: u64, pub swap_total: u64,
    pub disk_read: u64, pub disk_write: u64, pub net_down: u64, pub net_up: u64, pub gpu: Option<f32>,
    /// Name, CPU percent and memory of the busiest and the largest processes.
    pub top: Vec<(String, f32, u64)>,
}

impl Point {
    pub fn line(&self) -> String { serde_json::to_string(self).expect("numbers and names always serialise") + "\n" }
}

/// The points of the last half hour. After the clock was changed, those of another time are left out.
pub fn history(text: &str, now: i64) -> Vec<Point> {
    text.lines().filter_map(|l| serde_json::from_str::<Point>(l).ok()).filter(|p| (now - HISTORY_SPAN..=now + HISTORY_STEP).contains(&p.time)).collect()
}

/// Chosen by the user; the daemon applies it again at every start.
pub const POWER_PROFILE: &str = "/var/lib/breteus/power-profile";
/// Exists while the user sets the clock by hand.
pub const MANUAL_TIME: &str = "/var/lib/breteus/manual-time";

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Request {
    SetFirewall { enabled: bool },
    /// Answers with one progress line: a `firewall::Firewall` as JSON.
    Firewall,
    /// What happens to connections that no rule mentions.
    SetFirewallDefaults { allow_incoming: bool, allow_outgoing: bool },
    AddFirewallRule { rule: firewall::Rule },
    /// `line` as `Firewall` gave it.
    RemoveFirewallRule { line: String },
    SetFirewallLog { enabled: bool },
    /// Remove every rule and return to the defaults.
    ResetFirewall,
    AutoUpdates,
    SetAutoUpdates { enabled: bool },
    UpgradeSystem,
    /// `performance`, `balanced` or `power-saver`.
    SetPowerProfile { profile: String },
    /// Off lets the user set the clock.
    SetAutoTime { enabled: bool },
    /// `YYYY-MM-DD HH:MM:SS`, local time.
    SetTime { time: String },
    /// A name from the tz database, such as `Asia/Kolkata`.
    SetTimeZone { zone: String },
    InstallDeb { path: String },
    RemovePackage { name: String },
    /// Download and prepare the system that Android apps run in.
    SetUpAndroid,
    /// Into the Android that the caller has running. Refusals come back in Android's own words.
    InstallAndroidApp { path: String },
    RemoveAndroidApp { package: String },
    InstallDrivers,
    ChangePassword { old: String, new: String },
    AddUser { name: String, password: String, admin: bool },
    SetInitialPassword { password: String },
    /// Show the login screen beside the running session.
    SwitchUser,
    /// From the login screen, after the password was right: return to a session that is still open. `Flag(false)` if there is none.
    ResumeSession { user: String },
    /// Copy the caller's accent and wallpaper to the login screen.
    SetLoginTheme { accent: String, wallpaper: String },
    InstallToDisk(InstallPlan),
}

#[derive(Debug, Serialize, Deserialize)]
pub struct InstallPlan {
    pub disk: String,
    pub hostname: String,
    pub username: String,
    pub password: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum Reply {
    Progress(String),
    Flag(bool),
    Done,
    Error(String),
}

pub fn send<T: Serialize>(stream: &mut UnixStream, value: &T) -> io::Result<()> {
    let mut line = serde_json::to_vec(value)?;
    line.push(b'\n');
    stream.write_all(&line)
}

pub fn read_request(stream: &UnixStream) -> io::Result<Request> {
    let mut line = String::new();
    BufReader::new(stream.take(MAX_REQUEST)).read_line(&mut line)?;
    Ok(serde_json::from_str(&line)?)
}

/// Send one request and block until it finishes. `Some(flag)` for status queries.
pub fn call(request: &Request, mut progress: impl FnMut(String)) -> Result<Option<bool>, String> {
    let mut stream = UnixStream::connect(SOCKET).map_err(|e| format!("Breteus service is not running: {e}"))?;
    send(&mut stream, request).map_err(|e| e.to_string())?;
    for line in BufReader::new(stream).lines() {
        let line = line.map_err(|e| e.to_string())?;
        match serde_json::from_str(&line).map_err(|e| e.to_string())? {
            Reply::Progress(text) => progress(text),
            Reply::Flag(flag) => return Ok(Some(flag)),
            Reply::Done => return Ok(None),
            Reply::Error(e) => return Err(e),
        }
    }
    Err("Breteus service closed the connection".into())
}

pub fn authenticate(service: &str, user: &str, password: &str) -> Result<(), String> {
    use pam_client2::{Context, Flag, conv_mock::Conversation};
    let mut context = Context::new(service, None, Conversation::with_credentials(user, password)).map_err(|e| e.to_string())?;
    context.authenticate(Flag::NONE).map_err(|e| e.to_string())?;
    context.acct_mgmt(Flag::NONE).map_err(|e| e.to_string())
}

/// Login names accepted by the installer and the Users page.
pub fn valid_username(name: &str) -> bool {
    let mut chars = name.chars();
    name.len() <= 31 && chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
}

pub fn check_password(password: &str) -> Result<(), &'static str> {
    if password.chars().count() < 8 { return Err("Use at least 8 characters"); }
    // chpasswd reads user:password lines.
    if password.chars().any(char::is_control) { return Err("Control characters are not allowed"); }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_passwords() {
        assert!(valid_username("alex-k2"));
        for bad in ["", "Alex", "1a", "a:b", "a\nroot", "../x"] { assert!(!valid_username(bad), "{bad:?}"); }
        assert!(check_password("correct horse").is_ok());
        assert!(check_password("short").is_err());
        assert!(check_password("longenough\nroot:x").is_err());
    }

    #[test]
    fn history_keeps_the_last_half_hour() {
        let line = |time: i64| serde_json::to_string(&Point { time, cpu: 1.0, mem_used: 1, mem_total: 2, swap_used: 0, swap_total: 0, disk_read: 0, disk_write: 0, net_down: 0, net_up: 0, gpu: None, top: vec![] }).unwrap();
        let text = [line(100), line(5000), "{half a li".into(), line(6000), line(99_999)].join("\n");
        assert_eq!(history(&text, 6000).iter().map(|p| p.time).collect::<Vec<_>>(), [5000, 6000]);
    }

    #[test]
    fn request_wire_format() {
        let (mut a, b) = UnixStream::pair().unwrap();
        send(&mut a, &Request::SetFirewall { enabled: true }).unwrap();
        assert!(matches!(read_request(&b).unwrap(), Request::SetFirewall { enabled: true }));
    }
}
