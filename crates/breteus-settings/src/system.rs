//! About this computer, drivers, updates and installing from the live medium.
use crate::{heading, job};
use breteus_ipc::Request;
use breteus_ui::{gtk, gtk::{glib, prelude::*}, *};

fn value<'a>(text: &'a str, key: &str, sep: char) -> Option<&'a str> { text.lines().filter_map(|l| l.split_once(sep)).find(|l| l.0.trim() == key).map(|l| l.1.trim().trim_matches('"')) }
fn read(p: &str) -> String { std::fs::read_to_string(p).unwrap_or_default() }

/// Each graphics device with the kernel driver that owns it, from `lspci -k`.
fn graphics(lspci: &str) -> Vec<String> {
    let (mut out, mut in_gpu) = (Vec::new(), false);
    for l in lspci.lines() {
        if !l.starts_with(char::is_whitespace) {
            in_gpu = ["VGA compatible", "3D controller", "Display controller"].iter().any(|k| l.contains(k));
            if in_gpu { out.push(l.split_once(": ").map_or(l, |x| x.1).to_string()); }
        } else if in_gpu && let Some(d) = l.trim().strip_prefix("Kernel driver in use: ") && let Some(last) = out.last_mut() { last.push_str(&format!(" · driver {d}")); }
    }
    out
}

fn facts() -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = Vec::new();
    let mut add = |k: &str, t: String| if !t.is_empty() { v.push((k.into(), t)) };
    add("System", value(&read("/etc/os-release"), "PRETTY_NAME", '=').unwrap_or_default().into());
    add("Kernel", read("/proc/sys/kernel/osrelease").trim().into());
    add("Computer name", read("/proc/sys/kernel/hostname").trim().into());
    let cpu = read("/proc/cpuinfo");
    add("Processor", format!("{} · {} threads", value(&cpu, "model name", ':').unwrap_or("Unknown"), std::thread::available_parallelism().map_or(1, |n| n.get())));
    add("Memory", value(&read("/proc/meminfo"), "MemTotal", ':').and_then(|m| m.split(' ').next()?.parse::<u64>().ok()).map(|k| bytes(k * 1024)).unwrap_or_default());
    for g in graphics(&run(&["lspci", "-k"]).unwrap_or_default()) { add("Graphics", g); }
    // breteus-compositor chooses Cairo for virtual machines, safe graphics and computers without a render device.
    add("Drawing", if std::env::var("GSK_RENDERER").is_ok_and(|r| r == "cairo") { "Processor" } else { "Graphics card" }.into());
    if let Ok(o) = run(&["df", "-B1", "--output=size,avail", "/"]) && let Some(l) = o.lines().nth(1) {
        let n: Vec<u64> = l.split_whitespace().filter_map(|x| x.parse().ok()).collect();
        if n.len() == 2 { add("Disk", format!("{} free of {}", bytes(n[1]), bytes(n[0]))); }
    }
    add("Firmware", if std::path::Path::new("/sys/firmware/efi").exists() { "UEFI" } else { "Legacy BIOS" }.into());
    // systemd-detect-virt exits with 1 and prints "none" on real hardware.
    let vm = run(&["systemd-detect-virt", "--vm"]).unwrap_or_default().trim().to_string();
    if vm.is_empty() || vm == "none" { add("Virtual machine", "No".into()); } else {
        let agent = match vm.as_str() { "oracle" => "virtualbox-guest-utils", "vmware" => "open-vm-tools", "kvm" | "qemu" => "qemu-guest-agent", _ => "" };
        let state = if agent.is_empty() { "no guest service available".into() } else { let s = std::process::Command::new("systemctl").args(["is-active", agent]).output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default(); format!("{agent} {s}") };
        add("Virtual machine", format!("{vm} · {state}"));
    }
    v
}

/// Packages that `ubuntu-drivers devices` lists as (name, note).
fn drivers(text: &str) -> Vec<(String, String)> {
    text.lines().filter_map(|l| l.trim().strip_prefix("driver")).filter_map(|l| l.split_once(':')).filter_map(|l| l.1.split_once(" - ").map(|p| (p.0.trim().into(), p.1.trim().into()))).collect()
}

pub fn page() -> gtk::Widget {
    let page = vbox!(8;);
    if std::path::Path::new("/run/live/medium").exists() {
        let install = button("Install…", &["suggested"]);
        install.connect_clicked(|_| launch(&["breteus-installer"]));
        page.append(&row("Install Breteus on this computer", "You are using the live system. Changes are lost at shutdown.", &install));
    }
    let about = vbox!(4;);
    background(facts, glib::clone!(#[weak] about, move |f: Vec<(String, String)>| for (k, v) in f {
        let v = wrapped(&v, &["mono"]);
        // GTK measures letter-spaced text too narrow, and would break short words.
        v.set_wrap(v.text().chars().count() > 52);
        v.set_natural_wrap_mode(gtk::NaturalWrapMode::None);
        v.set_max_width_chars(52);
        v.set_justify(gtk::Justification::Right);
        v.set_selectable(true);
        about.append(&row(&k, "", &v));
    }));
    page.append(&heading("About"));
    page.append(&about);

    let update = button("Update now", &[]);
    update.connect_clicked(|b| job(b, "System update", Request::UpgradeSystem, |_| {}));
    page.append(&heading("Updates"));
    page.append(&row("All packages", "Downloads and installs every available update", &update));

    let list = vbox!(4;);
    let check = button("Check hardware", &[]);
    check.connect_clicked(glib::clone!(#[weak] list, move |b| {
        b.set_sensitive(false);
        let b = b.clone();
        background(|| run(&["ubuntu-drivers", "devices"]).map(|t| drivers(&t)), glib::clone!(#[weak] list, move |r: Result<Vec<(String, String)>, String>| {
            b.set_sensitive(true);
            clear_box(&list);
            match r {
                Err(e) => list.append(&wrapped(&e, &["error-text"])),
                Ok(d) if d.is_empty() => list.append(&label("No additional drivers are needed", &["muted"])),
                Ok(d) => {
                    for (name, note) in d { list.append(&row(&name, &note, &label("", &[]))); }
                    let install = button("Install recommended", &["suggested"]);
                    install.connect_clicked(|b| job(b, "Driver installation", Request::InstallDrivers, |_| {}));
                    list.append(&install);
                }
            }
        }));
    }));
    page.append(&heading("Drivers"));
    page.append(&row("Additional drivers", "NVIDIA and other vendor drivers from Ubuntu", &check));
    page.append(&list);
    page.upcast()
}

#[cfg(test)]
mod tests {
    #[test]
    fn parses_tools() {
        let l = "00:01.0 ISA bridge: X\n\tKernel driver in use: y\n00:02.0 VGA compatible controller: VMware SVGA II (rev 1)\n\tSubsystem: z\n\tKernel driver in use: vmwgfx\n";
        assert_eq!(super::graphics(l), ["VMware SVGA II (rev 1) · driver vmwgfx"]);
        let d = super::drivers("== /sys/x ==\nvendor   : NVIDIA\ndriver   : nvidia-driver-580 - distro non-free recommended\n");
        assert_eq!(d, [("nvidia-driver-580".to_string(), "distro non-free recommended".to_string())]);
    }
}
