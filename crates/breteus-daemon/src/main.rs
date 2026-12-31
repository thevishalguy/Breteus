//! Root helper. Every request is tied to the caller's kernel-reported uid and, where it changes the system, to a polkit action.
use breteus_ipc::*;
use std::{
    fs, io::{BufRead, BufReader, Read, Write}, os::{fd::AsRawFd, unix::{fs::{MetadataExt, OpenOptionsExt, PermissionsExt}, net::{UnixListener, UnixStream}}},
    path::Path, process::{Command, Stdio}, sync::{Mutex, atomic::{AtomicUsize, Ordering}}, thread, time::Duration,
};

type Res<T = ()> = Result<T, String>;
/// apt, dpkg and the installer must not run twice at once.
static HEAVY: Mutex<()> = Mutex::new(());
static CLIENTS: AtomicUsize = AtomicUsize::new(0);
const AUTO_UPGRADES: &str = "/etc/apt/apt.conf.d/20auto-upgrades";
const LOGIN_DIR: &str = "/var/lib/breteus/login";

struct Peer { pid: i32, uid: u32, start: u64 }

fn main() {
    let _ = fs::create_dir_all("/run/breteus");
    let _ = fs::remove_file(SOCKET);
    let listener = UnixListener::bind(SOCKET).expect("bind daemon socket");
    fs::set_permissions(SOCKET, fs::Permissions::from_mode(0o666)).expect("socket mode");
    thread::spawn(record);
    // Kept across restarts.
    if let Ok(p) = fs::read_to_string(POWER_PROFILE) && let Err(e) = set_power_profile(p.trim()) { eprintln!("power profile: {e}"); }
    for stream in listener.incoming() {
        let Ok(stream) = stream else { continue };
        if CLIENTS.fetch_add(1, Ordering::SeqCst) >= 32 { CLIENTS.fetch_sub(1, Ordering::SeqCst); continue; }
        thread::spawn(move || { serve(stream); CLIENTS.fetch_sub(1, Ordering::SeqCst); });
    }
}

/// Keep the last half hour of system load, for Task Manager.
fn record() {
    let mut sampler = sample::Sampler::new();
    let mut lines = 0;
    loop {
        thread::sleep(Duration::from_secs(HISTORY_STEP as u64));
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
        let mut write = || -> std::io::Result<()> {
            // Appending is cheap; now and then the old half is dropped.
            if lines % (HISTORY_SPAN / HISTORY_STEP) == 0 {
                let kept: String = history(&fs::read_to_string(HISTORY).unwrap_or_default(), now).iter().map(Point::line).collect();
                fs::write("/run/breteus/.history", kept)?;
                fs::rename("/run/breteus/.history", HISTORY)?;
            }
            fs::OpenOptions::new().create(true).append(true).open(HISTORY)?.write_all(sampler.sample().point(now).line().as_bytes())
        };
        if let Err(e) = write() { return eprintln!("load history: {e}"); }
        lines += 1;
    }
}

fn set_power_profile(profile: &str) -> Res {
    let governor = match profile { "performance" => "performance", "balanced" => "schedutil", "power-saver" => "powersave", _ => return Err("Unknown power profile".into()) };
    // This service drives the firmware and modern processors, but refuses what it has no driver for: Performance on many computers and in every virtual machine.
    if let Err(e) = output("busctl", &["set-property", "net.hadess.PowerProfiles", "/net/hadess/PowerProfiles", "net.hadess.PowerProfiles", "ActiveProfile", "s", profile]) { eprintln!("power-profiles-daemon: {e}"); }
    for cpu in fs::read_dir("/sys/devices/system/cpu/cpufreq").into_iter().flatten().flatten() {
        // Drivers without schedutil are the modern ones, handled above.
        let known = fs::read_to_string(cpu.path().join("scaling_available_governors")).unwrap_or_default();
        if known.contains("schedutil") && known.contains(governor) { fs::write(cpu.path().join("scaling_governor"), governor).map_err(|e| e.to_string())?; }
    }
    fs::write(POWER_PROFILE, profile).map_err(|e| e.to_string())
}

fn set_auto_time(enabled: bool) -> Res {
    if enabled { if let Err(e) = fs::remove_file(MANUAL_TIME) && e.kind() != std::io::ErrorKind::NotFound { return Err(e.to_string()); } } else { fs::write(MANUAL_TIME, "").map_err(|e| e.to_string())?; }
    // In VirtualBox its own service sets the clock and excludes the network one.
    if output("systemd-detect-virt", &["--vm"]).is_ok_and(|v| v.trim() == "oracle") { output("systemctl", &["restart", "virtualbox-guest-utils"])?; }
    else { output("timedatectl", &["set-ntp", if enabled { "true" } else { "false" }])?; }
    Ok(())
}

/// The rules as ufw words them, for example `allow 22/tcp`.
fn rule_lines() -> Res<Vec<String>> { Ok(output("ufw", &["show", "added"])?.lines().filter_map(|l| l.strip_prefix("ufw ")).map(String::from).collect()) }

fn firewall() -> Res<firewall::Firewall> {
    let read = |p: &str| fs::read_to_string(p).unwrap_or_default();
    let (state, defaults) = (read("/etc/ufw/ufw.conf"), read("/etc/default/ufw"));
    let rules = rule_lines()?.into_iter().map(|l| { let r = firewall::Rule::parse(&l).unwrap_or_else(|| firewall::Rule::rough(&l)); (l, r) }).collect();
    Ok(firewall::Firewall {
        enabled: state.lines().any(|l| l == "ENABLED=yes"), logging: !state.lines().any(|l| l == "LOGLEVEL=off"),
        allow_incoming: defaults.contains("DEFAULT_INPUT_POLICY=\"ACCEPT\""), allow_outgoing: defaults.contains("DEFAULT_OUTPUT_POLICY=\"ACCEPT\""),
        rules, listening: firewall::listeners(&output("ss", &["-Htulnp"])?),
        // Without a match journalctl reports failure.
        blocked: firewall::blocked(&output("journalctl", &["-k", "-b", "-o", "short-unix", "--no-pager", "-n", "500", "-g", "UFW BLOCK"]).unwrap_or_default()),
    })
}

/// Android runs for one user at a time, who alone decides about its apps.
fn own_android(peer: &Peer) -> Res {
    authorize(peer, "org.breteus.android.apps")?;
    let status = output("waydroid", &["status"])?;
    if peer.uid == 0 || status.lines().any(|l| l.starts_with("Session user:") && l.ends_with(&format!("({})", peer.uid))) { Ok(()) } else { Err("Android is not running for you".into()) }
}

fn android(command: &[&str], input: Option<fs::File>) -> Res {
    let mut child = Command::new("waydroid").args(["shell", "--"]).args(command).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| format!("waydroid: {e}"))?;
    // Through a pipe: LXC makes root the owner of a file that it gets as its input.
    let pipe = child.stdin.take();
    if let (Some(mut file), Some(mut pipe)) = (input, pipe) {
        // When Android refuses, it stops reading early. Its answer below says why.
        if let Err(e) = std::io::copy(&mut file, &mut pipe) { eprintln!("Android stopped reading the app: {e}"); }
    }
    let out = child.wait_with_output().map_err(|e| format!("waydroid: {e}"))?;
    let said = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    if said.lines().any(|l| l.trim() == "Success") { Ok(()) } else { Err(said.trim().to_string()) }
}

/// Android's own small network: names, addresses, and the way out. The firewall would block all three.
fn android_network() -> Res {
    for rule in [&["allow", "in", "on", "waydroid0", "to", "any", "port", "53"][..], &["allow", "in", "on", "waydroid0", "to", "any", "port", "67", "proto", "udp"], &["route", "allow", "in", "on", "waydroid0"]] { output("ufw", &[rule, &["comment", "Network for Android"]].concat())?; }
    Ok(())
}

fn set_up_android(out: &mut UnixStream) -> Res {
    const DIR: &str = "/var/lib/waydroid";
    let clean = || { if let Err(e) = fs::remove_dir_all(format!("{DIR}/cache_http")) && e.kind() != std::io::ErrorKind::NotFound { eprintln!("android: {e}"); } };
    // What is left of a download that broke off would be taken for a whole one.
    clean();
    let result = stream("env", &["PYTHONUNBUFFERED=1", "waydroid", "init", "-f", "-s", "VANILLA", "-c", "https://ota.waydro.id/system", "-v", "https://ota.waydro.id/vendor"], None, out);
    clean();
    result?;
    // Apps in windows of their own. Without a graphics card that Linux can draw with, Android has to draw with the processor.
    let mut settings = "persist.waydroid.multi_windows = true\n".to_string();
    let card = fs::read_dir("/dev/dri").is_ok_and(|d| d.flatten().any(|e| e.file_name().to_string_lossy().starts_with("renderD")));
    if !card || output("systemd-detect-virt", &["--vm"]).is_ok() { settings += "ro.hardware.gralloc = default\nro.hardware.egl = swiftshader\n"; }
    let file = format!("{DIR}/waydroid.cfg");
    let config = fs::read_to_string(&file).map_err(|e| format!("Android was not set up: {e}"))?;
    let config = if config.contains("[properties]") { config.replacen("[properties]\n", &format!("[properties]\n{settings}"), 1) } else { format!("{config}\n[properties]\n{settings}") };
    fs::write(&file, config).map_err(|e| e.to_string())?;
    output("waydroid", &["upgrade", "--offline"])?;
    android_network()
}

/// Sessions on this computer's own screen.
fn sessions() -> Res<Vec<Session>> {
    let list: Vec<Session> = serde_json::from_str(&output("loginctl", &["list-sessions", "--json=short"])?).map_err(|e| e.to_string())?;
    Ok(list.into_iter().filter(|s| s.seat.as_deref() == Some("seat0")).collect())
}
#[derive(serde::Deserialize)]
struct Session { session: String, user: String, seat: Option<String>, class: Option<String>, tty: Option<String> }

/// The consoles for further users; logind keeps the first six for text logins.
const CONSOLES: std::ops::RangeInclusive<u8> = 8..=12;
fn console_unit(vt: u8) -> String { format!("breteus-login@{vt}.service") }

fn switch_user() -> Res {
    let open = sessions()?;
    if let Some(s) = open.iter().find(|s| s.class.as_deref() == Some("greeter")) { return output("loginctl", &["activate", &s.session]).map(drop); }
    let taken = |vt: u8| open.iter().any(|s| s.tty.as_deref() == Some(&format!("tty{vt}"))) || output("systemctl", &["is-active", &console_unit(vt)]).is_ok();
    let vt = CONSOLES.into_iter().find(|vt| !taken(*vt)).ok_or("Too many people are logged in")?;
    let config = fs::read_to_string("/etc/greetd/config.toml").map_err(|e| e.to_string())?;
    let config: String = config.lines().map(|l| if l.starts_with("vt = ") { format!("vt = {vt}\n") } else { format!("{l}\n") }).collect();
    fs::write(format!("/run/breteus/greetd-{vt}.toml"), config).map_err(|e| e.to_string())?;
    output("systemctl", &["start", &console_unit(vt)]).map(drop)
}

fn resume_session(user: &str) -> Res<bool> {
    let open = sessions()?;
    let Some(s) = open.iter().find(|s| s.user == user && s.class.as_deref() == Some("user")) else { return Ok(false) };
    // Its lock screen opens on this signal. None may be running, if the user came here by another way.
    if let Err(e) = output("pkill", &["-USR1", "-u", user, "-x", "breteus-greeter"]) { eprintln!("no lock screen of {user} {e}"); }
    output("loginctl", &["activate", &s.session])?;
    // The extra login screen has served its purpose; it is where nobody but the greeter is.
    for g in open.iter().filter(|g| g.class.as_deref() == Some("greeter")) {
        if let Some(vt) = g.tty.as_deref().and_then(|t| t.strip_prefix("tty")?.parse().ok()).filter(|vt| CONSOLES.contains(vt)) { output("systemctl", &["--no-block", "stop", &console_unit(vt)])?; }
    }
    Ok(true)
}

fn serve(mut stream: UnixStream) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let reply = peer(&stream).and_then(|p| read_request(&stream).map_err(|e| e.to_string()).and_then(|r| handle(r, &p, &mut stream)));
    let _ = send(&mut stream, &match reply { Ok(Some(flag)) => Reply::Flag(flag), Ok(None) => Reply::Done, Err(e) => Reply::Error(e) });
}

fn peer(stream: &UnixStream) -> Res<Peer> {
    let mut cred = libc::ucred { pid: 0, uid: u32::MAX, gid: u32::MAX };
    let mut len = size_of::<libc::ucred>() as libc::socklen_t;
    // SAFETY: cred and len are valid for the size passed, and the fd is open.
    let rc = unsafe { libc::getsockopt(stream.as_raw_fd(), libc::SOL_SOCKET, libc::SO_PEERCRED, (&raw mut cred).cast(), &raw mut len) };
    if rc != 0 { return Err("cannot identify caller".into()); }
    let stat = fs::read_to_string(format!("/proc/{}/stat", cred.pid)).map_err(|_| "caller has exited")?;
    let start = start_time(&stat).ok_or("cannot identify caller")?;
    Ok(Peer { pid: cred.pid, uid: cred.uid, start })
}

/// Field 22 of /proc/PID/stat; the command name in field 2 may itself contain spaces and parentheses.
fn start_time(stat: &str) -> Option<u64> { stat.rsplit_once(") ")?.1.split(' ').nth(19)?.parse().ok() }

fn authorize(peer: &Peer, action: &str) -> Res {
    if peer.uid == 0 { return Ok(()); }
    let subject = format!("{},{},{}", peer.pid, peer.start, peer.uid);
    let ok = Command::new("pkcheck").args(["--action-id", action, "--process", &subject, "--allow-user-interaction"])
        .stdout(Stdio::null()).stderr(Stdio::null()).status().map_err(|e| format!("polkit: {e}"))?;
    if ok.success() { Ok(()) } else { Err("Not authorised".into()) }
}

fn handle(request: Request, peer: &Peer, out: &mut UnixStream) -> Res<Option<bool>> {
    match request {
        Request::AutoUpdates => return Ok(Some(fs::read_to_string(AUTO_UPGRADES).is_ok_and(|t| t.contains("Unattended-Upgrade \"1\"")))),
        Request::SetFirewall { enabled } => {
            authorize(peer, "org.breteus.system.configure")?;
            output("ufw", if enabled { &["--force", "enable"] } else { &["disable"] })?;
        }
        Request::Firewall => send(out, &Reply::Progress(serde_json::to_string(&firewall()?).map_err(|e| e.to_string())?)).map_err(|e| e.to_string())?,
        Request::SetFirewallDefaults { allow_incoming, allow_outgoing } => {
            authorize(peer, "org.breteus.system.configure")?;
            for (allow, way) in [(allow_incoming, "incoming"), (allow_outgoing, "outgoing")] { output("ufw", &["default", if allow { "allow" } else { "deny" }, way])?; }
        }
        Request::AddFirewallRule { rule } => {
            rule.check()?;
            authorize(peer, "org.breteus.system.configure")?;
            for c in rule.commands() { output("ufw", &c.iter().map(String::as_str).collect::<Vec<_>>())?; }
        }
        Request::RemoveFirewallRule { line } => {
            authorize(peer, "org.breteus.system.configure")?;
            // Only words that ufw itself gave are handed back to it.
            if !rule_lines()?.contains(&line) { return Err("This rule is gone already".into()); }
            output("ufw", &firewall::removal(&line))?;
        }
        Request::SetFirewallLog { enabled } => {
            authorize(peer, "org.breteus.system.configure")?;
            output("ufw", &["logging", if enabled { "low" } else { "off" }])?;
        }
        Request::ResetFirewall => {
            authorize(peer, "org.breteus.system.configure")?;
            // `ufw reset` would also turn it off for a moment and leave backups behind.
            for line in rule_lines()? { output("ufw", &firewall::removal(&line))?; }
            for a in [&["default", "deny", "incoming"][..], &["default", "allow", "outgoing"], &["logging", "low"], &["--force", "enable"]] { output("ufw", a)?; }
            if Path::new("/var/lib/waydroid/images").exists() { android_network()?; }
        }
        Request::SwitchUser => {
            authorize(peer, "org.breteus.login.switch")?;
            switch_user()?;
        }
        Request::ResumeSession { user } => {
            // Only the login screen, which has just checked this user's password.
            if user_of(peer.uid)? != "_greetd" { return Err("Not authorised".into()); }
            return Ok(Some(resume_session(&user)?));
        }
        Request::SetAutoUpdates { enabled } => {
            authorize(peer, "org.breteus.system.configure")?;
            let v = enabled as u8;
            fs::write(AUTO_UPGRADES, format!("APT::Periodic::Update-Package-Lists \"{v}\";\nAPT::Periodic::Unattended-Upgrade \"{v}\";\n")).map_err(|e| e.to_string())?;
        }
        Request::SetPowerProfile { profile } => {
            authorize(peer, "org.breteus.power.profile")?;
            set_power_profile(&profile)?;
        }
        Request::SetAutoTime { enabled } => {
            authorize(peer, "org.breteus.system.configure")?;
            set_auto_time(enabled)?;
        }
        Request::SetTime { time } => {
            if time.len() != 19 || !time.chars().all(|c| c.is_ascii_digit() || "-: ".contains(c)) || time.starts_with('-') { return Err("Invalid time".into()); }
            authorize(peer, "org.breteus.system.configure")?;
            output("timedatectl", &["set-time", &time])?;
        }
        Request::SetTimeZone { zone } => {
            if !zone.starts_with(|c: char| c.is_ascii_alphabetic()) || zone.contains("..") || !Path::new("/usr/share/zoneinfo").join(&zone).is_file() { return Err("Unknown time zone".into()); }
            authorize(peer, "org.breteus.system.configure")?;
            output("timedatectl", &["set-timezone", &zone])?;
        }
        Request::UpgradeSystem => {
            authorize(peer, "org.breteus.packages.manage")?;
            let _lock = heavy()?;
            stream("apt-get", &["update"], None, out)?;
            stream("apt-get", &["-y", "upgrade"], None, out)?;
        }
        Request::InstallDeb { path } => {
            authorize(peer, "org.breteus.packages.manage")?;
            let _lock = heavy()?;
            // Install a private copy, so the file cannot be swapped after the user approved it.
            let copy = "/var/cache/breteus/install.deb";
            fs::create_dir_all("/var/cache/breteus").map_err(|e| e.to_string())?;
            let result = (|| {
                let mut src = open_owned(&path, peer.uid)?;
                let mut magic = [0u8; 8];
                src.read_exact(&mut magic).map_err(|e| e.to_string())?;
                if &magic != b"!<arch>\n" { return Err("Not a Debian package".to_string()); }
                let mut dst = fs::File::create(copy).map_err(|e| e.to_string())?;
                dst.write_all(&magic).and_then(|_| std::io::copy(&mut src, &mut dst).map(drop)).map_err(|e| e.to_string())?;
                // A fresh system has no package lists yet, and dependencies come from there. Offline, a self-contained package still installs.
                if let Err(e) = stream("apt-get", &["update"], None, out) { eprintln!("package lists not updated: {e}"); }
                stream("apt-get", &["install", "-y", "--allow-downgrades", copy], None, out)
            })();
            let _ = fs::remove_file(copy);
            if result.is_err() { repair(out); }
            clean(out);
            result?;
        }
        Request::RemovePackage { name } => {
            if !valid_package(&name) { return Err("Invalid package name".into()); }
            authorize(peer, "org.breteus.packages.manage")?;
            let _lock = heavy()?;
            // Without --allow-remove-essential apt itself refuses to break the base system.
            stream("apt-get", &["remove", "-y", "--", &name], None, out)?;
        }
        Request::SetUpAndroid => {
            authorize(peer, "org.breteus.packages.manage")?;
            let _lock = heavy()?;
            set_up_android(out)?;
        }
        Request::InstallAndroidApp { path } => {
            own_android(peer)?;
            let file = open_owned(&path, peer.uid)?;
            let size = file.metadata().map_err(|e| e.to_string())?.len().to_string();
            android(&["cmd", "package", "install", "-r", "-S", &size], Some(file))?;
        }
        Request::RemoveAndroidApp { package } => {
            if package.len() > 200 || !package.starts_with(|c: char| c.is_ascii_alphabetic()) || !package.chars().all(|c| c.is_ascii_alphanumeric() || "._".contains(c)) { return Err("Invalid package name".into()); }
            own_android(peer)?;
            android(&["cmd", "package", "uninstall", &package], None)?;
        }
        Request::InstallDrivers => {
            authorize(peer, "org.breteus.packages.manage")?;
            let _lock = heavy()?;
            stream("apt-get", &["update"], None, out)?;
            stream("ubuntu-drivers", &["install"], None, out)?;
        }
        Request::ChangePassword { old, new } => {
            check_password(&new)?;
            let user = user_of(peer.uid)?;
            authenticate("breteus-daemon", &user, &old).map_err(|_| "Current password is wrong")?;
            // shortcut: the login keyring keeps the old password and asks for it once, until this goes through pam_chauthtok.
            set_password(&user, &new)?;
        }
        Request::AddUser { name, password, admin } => {
            if !valid_username(&name) { return Err("Use lowercase letters, digits, - and _".into()); }
            check_password(&password)?;
            authorize(peer, "org.breteus.system.configure")?;
            output("useradd", &["-m", "-s", "/bin/bash", "-G", if admin { "sudo,audio,video,netdev,plugdev" } else { "audio,video,plugdev" }, &name])?;
            if let Err(e) = set_password(&name, &password) {
                // An account that nobody can use would only block the name.
                output("userdel", &["-r", &name])?;
                return Err(e);
            }
        }
        Request::SetInitialPassword { password } => {
            // Only the login screen, only on a live image that has no password yet.
            if user_of(peer.uid)? != "_greetd" && peer.uid != 0 { return Err("Not authorised".into()); }
            check_password(&password)?;
            let _lock = heavy()?;
            if !Path::new(NEEDS_PASSWORD).exists() { return Err("A password is already set".into()); }
            set_password("breteus", &password)?;
            fs::remove_file(NEEDS_PASSWORD).map_err(|e| e.to_string())?;
        }
        Request::SetLoginTheme { accent, wallpaper } => {
            authorize(peer, "org.breteus.login.theme")?;
            set_login_theme(&accent, &wallpaper, peer.uid)?;
        }
        Request::InstallToDisk(plan) => {
            if !Path::new("/run/live/medium").exists() { return Err("Only available when started from the installer medium".into()); }
            if !valid_username(&plan.username) || plan.username == "root" { return Err("Invalid user name".into()); }
            if !valid_hostname(&plan.hostname) { return Err("Invalid computer name".into()); }
            if !valid_disk(&plan.disk) { return Err("Not a disk".into()); }
            check_password(&plan.password)?;
            authorize(peer, "org.breteus.system.install")?;
            let _lock = heavy()?;
            stream("/usr/lib/breteus/install-to-disk", &[&plan.disk, &plan.hostname, &plan.username], Some(&plan.password), out)?;
        }
    }
    Ok(None)
}

fn heavy() -> Res<std::sync::MutexGuard<'static, ()>> { HEAVY.try_lock().map_err(|_| "Another system change is running".into()) }

fn valid_package(name: &str) -> bool {
    name.len() > 1 && name.starts_with(|c: char| c.is_ascii_alphanumeric())
        && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "+-.".contains(c)) && !name.ends_with(['+', '-'])
}
fn valid_hostname(name: &str) -> bool {
    (1..=63).contains(&name.len()) && !name.starts_with('-') && !name.ends_with('-') && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}
/// `/dev/NAME` where the kernel lists NAME as a whole block device.
fn valid_disk(path: &str) -> bool {
    path.strip_prefix("/dev/").is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_alphanumeric()) && Path::new("/sys/block").join(n).exists())
}

fn user_of(uid: u32) -> Res<String> {
    fs::read_to_string("/etc/passwd").map_err(|e| e.to_string())?.lines().map(|l| l.split(':').collect::<Vec<_>>())
        .find(|f| f.len() > 2 && f[2] == uid.to_string()).map(|f| f[0].to_string()).ok_or("Unknown user".into())
}

fn set_password(user: &str, password: &str) -> Res {
    let mut child = Command::new("chpasswd").stdin(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| e.to_string())?;
    child.stdin.take().expect("piped").write_all(format!("{user}:{password}\n").as_bytes()).map_err(|e| e.to_string())?;
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if out.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&out.stderr).trim().to_string()) }
}

/// Open a file the caller owns, or a system file, checking the opened descriptor rather than the path.
fn open_owned(path: &str, uid: u32) -> Res<fs::File> {
    let file = fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(path).map_err(|e| e.to_string())?;
    let meta = file.metadata().map_err(|e| e.to_string())?;
    let shared = path.starts_with("/usr/share/backgrounds/") && !path.contains("..");
    if meta.is_file() && (meta.uid() == uid || shared) { Ok(file) } else { Err("That file does not belong to you".into()) }
}

fn set_login_theme(accent: &str, wallpaper: &str, uid: u32) -> Res {
    if accent.len() != 7 || !accent.starts_with('#') || !accent[1..].bytes().all(|b| b.is_ascii_hexdigit()) { return Err("Invalid colour".into()); }
    let mut data = Vec::new();
    open_owned(wallpaper, uid)?.take(64 << 20).read_to_end(&mut data).map_err(|e| e.to_string())?;
    let image = data.starts_with(b"\x89PNG") || data.starts_with(b"\xff\xd8\xff") || (data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WEBP"));
    if !image { return Err("Wallpaper must be PNG, JPEG or WebP".into()); }
    let write = |name: &str, bytes: &[u8]| {
        let (tmp, dst) = (format!("{LOGIN_DIR}/.{name}.new"), format!("{LOGIN_DIR}/{name}"));
        fs::write(&tmp, bytes).and_then(|_| fs::rename(&tmp, &dst)).map_err(|e| e.to_string())
    };
    fs::create_dir_all(LOGIN_DIR).map_err(|e| e.to_string())?;
    write("wallpaper", &data)?;
    write("theme.toml", format!("[appearance]\naccent = \"{accent}\"\nwallpaper = \"{LOGIN_DIR}/wallpaper\"\n").as_bytes())
}

fn output(program: &str, args: &[&str]) -> Res<String> {
    let out = Command::new(program).args(args).env("LC_ALL", "C").output().map_err(|e| format!("{program}: {e}"))?;
    if out.status.success() { Ok(String::from_utf8_lossy(&out.stdout).into_owned()) } else { Err(String::from_utf8_lossy(&out.stderr).trim().to_string()) }
}

/// Run a long command, forwarding its output line by line. It keeps running if the window is closed, so dpkg is never cut short.
fn stream(program: &str, args: &[&str], stdin: Option<&str>, out: &mut UnixStream) -> Res {
    let mut child = Command::new("/bin/sh").args(["-c", "exec 2>&1; exec \"$@\"", "sh", program]).args(args)
        .env("DEBIAN_FRONTEND", "noninteractive").env("LC_ALL", "C.UTF-8")
        .stdin(if stdin.is_some() { Stdio::piped() } else { Stdio::null() }).stdout(Stdio::piped()).spawn().map_err(|e| format!("{program}: {e}"))?;
    if let Some(text) = stdin { child.stdin.take().expect("piped").write_all(format!("{text}\n").as_bytes()).map_err(|e| e.to_string())?; }
    let mut lines = Vec::new();
    // Some programs show progress in one line that they write again and again, each time after a carriage return.
    let mut from = BufReader::new(child.stdout.take().expect("piped"));
    let mut part = Vec::new();
    loop {
        let (used, ended) = match from.fill_buf() { Ok([]) | Err(_) => (0, true), Ok(d) => { let n = d.iter().position(|b| b"\r\n".contains(b)); part.extend_from_slice(&d[..n.unwrap_or(d.len())]); (n.map_or(d.len(), |n| n + 1), n.is_some()) } };
        from.consume(used);
        if !ended { continue; }
        let line = String::from_utf8_lossy(&std::mem::take(&mut part)).trim().to_string();
        if line.is_empty() { if used == 0 { break; } continue; }
        let _ = send(out, &Reply::Progress(line.clone()));
        lines.push(line);
    }
    if child.wait().map_err(|e| e.to_string())?.success() { Ok(()) } else { Err(reason(&lines)) }
}

/// Downloaded packages are of no use once installed, and the live session keeps them in memory.
fn clean(out: &mut UnixStream) { if let Err(e) = stream("apt-get", &["clean"], None, out) { eprintln!("clean: {e}"); } }

/// A failed installation can leave packages half configured, and apt then refuses every later request.
fn repair(out: &mut UnixStream) {
    for args in [&["--configure", "-a"][..], &["-y", "--fix-broken", "install"]] {
        if let Err(e) = stream(if args[0] == "--configure" { "dpkg" } else { "apt-get" }, args, None, out) { eprintln!("repair: {e}"); }
    }
}

/// The lines that explain a failure. apt ends with solver details that mean nothing on their own.
fn reason(lines: &[String]) -> String {
    if lines.iter().any(|l| l.contains("No space left on device")) { return "The disk is full.".into(); }
    // dpkg gives its reason on the line after this one.
    if let Some(i) = lines.iter().position(|l| l.starts_with("dpkg: error processing")) && let Some(l) = lines.get(i + 1) { return l.clone(); }
    let mut why: Vec<&str> = lines.iter().filter(|l| l.contains("Depends: ") || l.contains("Conflicts: ")).map(String::as_str).take(4).collect();
    why.extend(lines.iter().find(|l| l.starts_with("E: ")).map(|l| &l[3..]));
    if why.is_empty() { lines.last().cloned().unwrap_or_default() } else { why.join("\n") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_validation() {
        assert!(valid_package("libfoo2.0-dev"));
        // A trailing + or - changes apt's meaning; a leading dash is an option.
        for bad in ["", "-o", "vim-", "vim+", "a b", "a/b", "../x"] { assert!(!valid_package(bad), "{bad:?}"); }
        assert!(valid_hostname("breteus") && !valid_hostname("-a") && !valid_hostname("a b") && !valid_hostname(""));
        for bad in ["/dev/", "/dev/../etc", "/etc/passwd", "sda", "/dev/sda;x"] { assert!(!valid_disk(bad), "{bad:?}"); }
    }

    #[test]
    fn failure_reasons() {
        let l = |t: &str| t.lines().map(|l| l.trim().to_string()).collect::<Vec<_>>();
        assert_eq!(reason(&l("The following packages have unmet dependencies:\n a : Depends: b but it is not installable\nE: Unable to correct problems.\nE: More context:\n [no choices]")), "a : Depends: b but it is not installable\nUnable to correct problems.");
        assert_eq!(reason(&l("Copying\nThe disk is too small")), "The disk is too small");
        assert_eq!(reason(&l("dpkg: error processing archive x.deb (--unpack):\ncannot copy: No space left on device\nE: Sub-process /usr/bin/dpkg returned an error code (1)")), "The disk is full.");
        assert_eq!(reason(&l("dpkg: error processing package x (--configure):\npost-installation script failed\nE: Sub-process /usr/bin/dpkg returned an error code (1)")), "post-installation script failed");
        assert_eq!(reason(&[]), "");
    }

    #[test]
    fn start_time_survives_odd_names() {
        let tail = (3..=52).map(|n| n.to_string()).collect::<Vec<_>>().join(" ");
        assert_eq!(start_time(&format!("7 (a) b) {tail}")), Some(22));
    }
}
