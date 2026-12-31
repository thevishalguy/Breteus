//! labwc (wlroots) backend.
use breteus_compositor_iface::{Backend, Session};
use breteus_config::{Config, Keymap};
use breteus_theme as theme;
use std::{fs, io, os::unix::process::CommandExt, path::Path, process::Command};

pub struct Labwc;

impl Backend for Labwc {
    fn configure(&self, config: &Config, dir: &Path, session: &Session) -> io::Result<()> {
        let theme_dir = dir.join("themes/Breteus/labwc");
        fs::create_dir_all(&theme_dir)?;
        let desktop = matches!(session, Session::Desktop);
        fs::write(dir.join("rc.xml"), rc_xml(config, desktop))?;
        fs::write(theme_dir.join("themerc"), theme::labwc_theme(config))?;
        for (name, color, glyph) in [
            ("close", theme::ERROR, "M4 4L8 8M8 4L4 8"), ("iconify", theme::WARNING, "M3.5 6H8.5"),
            ("max", theme::SUCCESS, "M6 3.5V8.5M3.5 6H8.5"), ("max_toggled", theme::SUCCESS, "M3.5 6H8.5M4 4H8M4 8H8"),
        ] {
            let hover = match name { "max_toggled" => "max_toggled_hover".to_string(), n => format!("{n}_hover") };
            fs::write(theme_dir.join(format!("{name}-active.svg")), theme::window_button(color, None))?;
            fs::write(theme_dir.join(format!("{name}-inactive.svg")), theme::window_button(theme::CONTAINER_HIGHEST, None))?;
            for state in ["active", "inactive"] { fs::write(theme_dir.join(format!("{hover}-{state}.svg")), theme::window_button(color, Some(glyph)))?; }
        }
        let i = &config.input;
        fs::write(dir.join("environment"), format!("XKB_DEFAULT_LAYOUT={}\nXCURSOR_THEME=Adwaita\nXCURSOR_SIZE=24\n", i.layout))?;
        fs::write(dir.join("menu.xml"), menu_xml(config.session.workspaces))?;
        if desktop {
            // labwc exports only part of this itself, and services started by systemd or D-Bus need all of it.
            fs::write(dir.join("autostart"), "dbus-update-activation-environment --systemd WAYLAND_DISPLAY DISPLAY XDG_CURRENT_DESKTOP XDG_SESSION_DESKTOP XDG_SESSION_TYPE XDG_SESSION_ID LABWC_PID GSK_RENDERER WINEDEBUG XCURSOR_THEME XCURSOR_SIZE\n\
                # Still active after a crash of the last compositor, with a shell that has given up: start clean.\n\
                if systemctl --user --quiet is-active graphical-session.target; then systemctl --user stop graphical-session.target; systemctl --user reset-failed; fi\nsystemctl --user start breteus-session.target\n")?;
            fs::write(dir.join("shutdown"), "systemctl --user stop breteus-session.target\n")?;
        }
        Ok(())
    }

    fn exec(&self, dir: &Path, session: &Session) -> io::Error {
        let mut cmd = Command::new("labwc");
        cmd.arg("-C").arg(dir).env("XDG_CURRENT_DESKTOP", "Breteus:wlroots").env("XDG_SESSION_DESKTOP", "breteus").env("XDG_SESSION_TYPE", "wayland");
        // labwc looks for themes in XDG data directories.
        let data = std::env::var("XDG_DATA_DIRS").unwrap_or_else(|_| "/usr/local/share:/usr/share".into());
        cmd.env("XDG_DATA_DIRS", format!("{data}:{}", dir.display()));
        if let Session::Kiosk(command) = session {
            // The login screen needs neither desktop portals nor network folders, and must not wait for either.
            cmd.args(["-S", command]).env("GDK_DEBUG", "no-portals").env("GIO_USE_VFS", "local").env("GSETTINGS_BACKEND", "memory");
        }
        let gpu = fs::read_dir("/dev/dri").is_ok_and(|d| d.flatten().any(|e| e.file_name().to_string_lossy().starts_with("renderD")));
        let safe = fs::read_to_string("/proc/cmdline").is_ok_and(|c| c.split_whitespace().any(|w| w == "breteus.safe"));
        if !gpu || safe || virtual_machine() {
            // Pixman and Cairo draw on the CPU directly: lighter and more dependable than llvmpipe or a guest's 3D driver.
            // The pointer still goes to the (virtual) graphics chip: drawn here, every movement would redraw the screen.
            cmd.env("WLR_RENDERER", "pixman").env("GSK_RENDERER", "cairo");
        }
        // Each app would load a graphics driver of its own, which takes up to 100 MB; with 3 GB or less that memory serves better elsewhere.
        if little_memory() { cmd.env("GSK_RENDERER", "cairo"); }
        // Notes for Wine's developers, by the thousand; real errors stay.
        cmd.env("WINEDEBUG", "fixme-all");
        cmd.env("WLR_RENDERER_ALLOW_SOFTWARE", "1").exec()
    }

    fn reload(&self) -> io::Result<()> {
        let pid = std::env::var("LABWC_PID").map_err(|_| io::Error::other("not running inside the desktop session"))?;
        let ok = Command::new("kill").args(["-HUP", &pid]).status()?.success();
        if ok { Ok(()) } else { Err(io::Error::other("compositor is not running")) }
    }
}

fn little_memory() -> bool {
    let info = fs::read_to_string("/proc/meminfo").unwrap_or_default();
    info.lines().find_map(|l| l.strip_prefix("MemTotal:")?.split_whitespace().next()?.parse::<u64>().ok()).is_some_and(|kb| kb < 3_200_000)
}

fn virtual_machine() -> bool {
    Command::new("systemd-detect-virt").args(["--vm", "--quiet"]).status().is_ok_and(|s| s.success())
}

fn menu_xml(workspaces: u32) -> String {
    let item = |label: &str, action: &str| format!("<item label=\"{label}\"><action name={action}/></item>\n");
    let moves: String = (1..=workspaces).map(|n| item(&format!("Move to workspace {n}"), &format!("\"SendToDesktop\" to=\"{n}\""))).collect();
    let first: String = [("Minimize", "\"Iconify\""), ("Maximize", "\"ToggleMaximize\""), ("Full screen", "\"ToggleFullscreen\""), ("Always on top", "\"ToggleAlwaysOnTop\"")].map(|(l, a)| item(l, a)).concat();
    format!("<?xml version=\"1.0\"?>\n<openbox_menu>\n<menu id=\"client-menu\">\n{first}<separator/>\n{moves}<separator/>\n{}</menu>\n<menu id=\"root-menu\"/>\n</openbox_menu>\n", item("Close", "\"Close\""))
}

fn rc_xml(config: &Config, desktop: bool) -> String {
    let i = &config.input;
    let yes = |b| if b { "yes" } else { "no" };
    let mut keys = String::new();
    if desktop {
        // On the macOS keymap, Super takes the role Alt/Ctrl have on Windows.
        let mac = config.session.keymap == Keymap::Macos;
        let shell = |action: &str| format!("<action name=\"Execute\" command=\"gapplication action org.breteus.Shell {action}\"/>");
        let run = |cmd: &str| format!("<action name=\"Execute\" command=\"{cmd}\"/>");
        let snap = |dir: &str| format!("<action name=\"SnapToEdge\" direction=\"{dir}\"/>");
        let act = |name: &str| format!("<action name=\"{name}\"/>");
        let mut bind = |key: &str, action: String| keys += &format!("<keybind key=\"{key}\">{action}</keybind>\n");
        bind("W-space", shell("search"));
        bind("W-l", run("breteus-greeter --lock"));
        bind("W-e", run("breteus-files"));
        bind("W-i", run("breteus-settings"));
        bind("W-Return", run("breteus-terminal"));
        // The keys Windows uses.
        for (key, action) in [("W-r", "run"), ("W-d", "show-desktop"), ("W-x", "quick-links"), ("W-m", "minimize-all"), ("W-S-m", "restore-all"), ("W-n", "notifications"), ("W-s", "search"), ("W-q", "search"), ("C-Escape", "start"), ("W-Tab", "workspaces"), ("C-W-d", "new-workspace"), ("C-W-F4", "close-workspace")] {
            if !(mac && ["W-m", "W-q"].contains(&key)) { bind(key, shell(action)); }
        }
        for (key, page) in [("W-k", "bluetooth"), ("W-p", "displays"), ("W-Pause", "about")] { bind(key, run(&format!("breteus-settings --page {page}"))); }
        bind("A-space", "<action name=\"ShowMenu\" menu=\"client-menu\"/>".into());
        for (key, dir) in [("W-S-Left", "left"), ("W-S-Right", "right")] { bind(key, format!("<action name=\"MoveToOutput\" direction=\"{dir}\" wrap=\"yes\"/>")); }
        for (key, dir) in [("C-W-Left", "left"), ("C-W-Right", "right")] { bind(key, format!("<action name=\"GoToDesktop\" to=\"{dir}\"/>")); }
        for (key, name) in [("W-equal", "ZoomIn"), ("W-plus", "ZoomIn"), ("W-KP_Add", "ZoomIn"), ("W-minus", "ZoomOut"), ("W-KP_Subtract", "ZoomOut"), ("W-Escape", "ToggleMagnify")] { bind(key, act(name)); }
        bind("W-a", shell("control-center"));
        // Game Bar, with the keys of Windows.
        for (key, does) in [("W-g", ""), ("W-A-r", " --record"), ("W-A-m", " --mute"), ("W-A-Print", " --screenshot")] { bind(key, run(&format!("breteus-gamebar{does}"))); }
        bind("C-A-Escape", run("breteus-taskmgr --force-quit"));
        bind("C-S-Escape", run("breteus-taskmgr"));
        bind("C-A-Delete", run("breteus-taskmgr"));
        bind("W-Left", snap("left"));
        bind("W-Right", snap("right"));
        bind("W-Up", act("ToggleMaximize"));
        bind("W-Down", act("Iconify"));
        bind("A-Tab", act("NextWindow"));
        bind("A-S-Tab", act("PreviousWindow"));
        // As on Windows: it closes the window in use, and without one it offers to shut down.
        // The window must also be on this workspace: labwc may still count one as focused that the user has just left behind.
        let close = |none: &str| format!("<action name=\"ForEach\"><query focused=\"yes\" desktop=\"current\"/><then>{}</then><none>{none}</none></action>", act("Close"));
        bind("A-F4", close(&shell("power")));
        bind("F11", act("ToggleFullscreen"));
        for n in 1..=config.session.workspaces {
            bind(&format!("C-W-{n}"), format!("<action name=\"GoToDesktop\" to=\"{n}\"/>"));
            bind(&format!("W-S-{n}"), format!("<action name=\"SendToDesktop\" to=\"{n}\"/>"));
        }
        for n in 1..=9 { bind(&format!("W-{n}"), shell(&format!("task {n}"))); }
        // Pressed by the shell before it removes a workspace: the windows of workspace `from` and all later ones move down by one.
        // labwc offers no other way to move windows from outside, and by itself it can only drop the last workspace. F28 and up exist on no keyboard.
        for from in 2..=config.session.workspaces {
            let step = |n: u32| format!("<action name=\"ForEach\"><query desktop=\"{n}\"/><then><action name=\"SendToDesktop\" to=\"{}\" follow=\"no\"/></then></action>", n - 1);
            bind(&format!("F{}", 26 + from), (from..=config.session.workspaces).map(step).collect());
        }
        if mac {
            bind("W-q", close(""));
            bind("W-w", close(""));
            bind("W-m", act("Iconify"));
            bind("W-C-f", act("ToggleFullscreen"));
        }
        // Into Pictures and onto the clipboard. The second kind lets the user draw the area. No && here: labwc turns it into a single &.
        let picture = |area: &str| run(&format!("sh -c 'mkdir -p ~/Pictures; f=~/Pictures/screenshot-$(date +%Y%m%d-%H%M%S).png; {area}; wl-copy -t image/png &lt; $f'"));
        for key in ["Print", "W-Print"] { bind(key, picture("grim $f")); }
        for key in ["S-Print", "W-S-s"] { bind(key, picture("a=$(slurp) || exit; grim -g &quot;$a&quot; $f")); }
        for (key, cmd) in [
            ("XF86AudioRaiseVolume", "wpctl set-volume -l 1 @DEFAULT_AUDIO_SINK@ 5%+"), ("XF86AudioLowerVolume", "wpctl set-volume @DEFAULT_AUDIO_SINK@ 5%-"),
            ("XF86AudioMute", "wpctl set-mute @DEFAULT_AUDIO_SINK@ toggle"), ("XF86AudioMicMute", "wpctl set-mute @DEFAULT_AUDIO_SOURCE@ toggle"),
            ("XF86MonBrightnessUp", "brightnessctl set 5%+"), ("XF86MonBrightnessDown", "brightnessctl set 5%-"),
        ] { bind(key, run(cmd)); }
        keys += &format!("<keybind key=\"Super_L\" onRelease=\"yes\">{}</keybind>\n", shell("start"));
    }
    format!(r#"<?xml version="1.0"?>
<labwc_config>
<core><decoration>server</decoration><gap>8</gap><adaptiveSync>no</adaptiveSync><xwaylandPersistence>no</xwaylandPersistence></core>
<theme><name>Breteus</name><cornerRadius>2</cornerRadius><keepBorder>yes</keepBorder><dropShadows>no</dropShadows>
<titlebar><layout>close,iconify,max:</layout><showTitle>yes</showTitle></titlebar>
<font place="ActiveWindow"><name>Work Sans</name><size>10</size><weight>semibold</weight></font>
<font place="InactiveWindow"><name>Work Sans</name><size>10</size></font>
<font place="MenuItem"><name>Work Sans</name><size>10</size></font><font place="OnScreenDisplay"><name>Work Sans</name><size>10</size></font></theme>
<placement><policy>cascade</policy></placement>
<desktops number="{}"/>
<snapping><overlay enabled="yes"/><topMaximize>yes</topMaximize></snapping>
<keyboard><repeatRate>{}</repeatRate><repeatDelay>{}</repeatDelay>
{keys}</keyboard>
<mouse><default/></mouse>
<libinput><device category="default"><naturalScroll>{}</naturalScroll><pointerSpeed>{}</pointerSpeed><tap>{}</tap></device></libinput>
<windowRules>
<windowRule identifier="org.breteus.Dialog" serverDecoration="no" fixedPosition="yes"/>
<!-- The window without a title in which Wine shows the tray icons of Windows programs. -->
<windowRule identifier="explorer.exe" title="" serverDecoration="no" skipTaskbar="yes"><action name="MoveToEdge" direction="right" snapWindows="no"/><action name="MoveToEdge" direction="down" snapWindows="no"/></windowRule>
</windowRules>
</labwc_config>
"#, if desktop { config.session.workspaces } else { 1 }, i.repeat_rate, i.repeat_delay, yes(i.natural_scroll), i.pointer_speed, yes(i.tap_to_click))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_a_complete_configuration() {
        let dir = std::env::temp_dir().join(format!("breteus-labwc-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        Labwc.configure(&Config::default(), &dir, &Session::Desktop).unwrap();
        let rc = fs::read_to_string(dir.join("rc.xml")).unwrap();
        assert_eq!(rc.matches("<keybind ").count(), rc.matches("</keybind>").count());
        assert!(rc.contains("close,iconify,max:") && rc.contains("<desktops number=\"4\"/>"));
        // Removing workspace 3 of 4 moves the windows of 3 and 4.
        let line = rc.lines().find(|l| l.contains("\"F29\"")).unwrap();
        assert!(line.contains("<query desktop=\"3\"/>") && line.contains("<query desktop=\"4\"/>") && !line.contains("<query desktop=\"2\"/>"));
        assert_eq!(fs::read_to_string(dir.join("menu.xml")).unwrap().matches("SendToDesktop").count(), 4);
        // A key bound twice would do two things.
        let mut keys: Vec<&str> = rc.split("<keybind key=\"").skip(1).filter_map(|k| k.split('"').next()).collect();
        let all = keys.len();
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), all);
        assert!(dir.join("themes/Breteus/labwc/close_hover-active.svg").exists());
        fs::remove_dir_all(dir).unwrap();
    }
}
