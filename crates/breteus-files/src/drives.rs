//! Drives of this computer and how full they are.
use breteus_ui::{gtk, gtk::{gio, prelude::*}, *};
use std::path::Path;

pub struct Drive { pub name: String, pub icon: &'static str, pub root: Option<gio::File>, pub volume: Option<gio::Volume>, pub mount: Option<gio::Mount>, pub size: u64 }

/// Mount points of real partitions that GIO leaves out, such as a separate /home.
fn other_mounts(text: &str) -> Vec<String> {
    let mut seen = Vec::new();
    text.lines().filter_map(|l| { let mut f = l.split(' '); Some((f.next()?, f.next()?.replace("\\040", " "), f.next()?)) })
        .filter(|(device, at, kind)| device.starts_with("/dev/") && *kind != "squashfs" && at != "/" && !["/boot", "/run/live", "/media", "/run/media", "/mnt/wslg"].iter().any(|p| at.starts_with(p)))
        .filter(|(device, _, _)| { let new = !seen.contains(&device.to_string()); seen.push(device.to_string()); new }).map(|m| m.1).collect()
}

pub fn list() -> Vec<Drive> {
    let mut out = vec![Drive { name: "System".into(), icon: "hard_drive", root: Some(gio::File::for_path("/")), volume: None, mount: None, size: 0 }];
    let monitor = gio::VolumeMonitor::get();
    for v in monitor.volumes() {
        let mount = v.get_mount();
        // Size of the partition, in units of 512 bytes, for drives that are not open yet.
        let size = v.identifier("unix-device").and_then(|d| std::fs::read_to_string(Path::new("/sys/class/block").join(Path::new(&d).file_name()?).join("size")).ok()).and_then(|s| s.trim().parse::<u64>().ok()).unwrap_or(0) * 512;
        let icon = if v.drive().is_some_and(|d| d.is_removable()) || v.can_eject() { "usb" } else { "hard_drive" };
        out.push(Drive { name: v.name().into(), icon, root: mount.as_ref().map(|m| m.root()), mount, volume: Some(v), size });
    }
    for m in monitor.mounts() { if m.volume().is_none() && !m.is_shadowed() { out.push(Drive { name: m.name().into(), icon: "usb", root: Some(m.root()), volume: None, mount: Some(m), size: 0 }); } }
    for at in other_mounts(&std::fs::read_to_string("/proc/self/mounts").unwrap_or_default()) {
        let f = gio::File::for_path(&at);
        if !out.iter().any(|d| d.root.as_ref().is_some_and(|r| r.equal(&f))) { out.push(Drive { name: at, icon: "hard_drive", root: Some(f), volume: None, mount: None, size: 0 }); }
    }
    out
}

impl Drive {
    /// (used, total) in bytes.
    pub fn usage(&self) -> Option<(u64, u64)> {
        let i = self.root.as_ref()?.query_filesystem_info("filesystem::size,filesystem::free", gio::Cancellable::NONE).ok()?;
        let total = i.attribute_uint64("filesystem::size");
        (total > 0).then(|| (total - i.attribute_uint64("filesystem::free").min(total), total))
    }
    pub fn bar(&self) -> Option<gtk::ProgressBar> {
        let (used, total) = self.usage()?;
        let share = used as f64 / total as f64;
        let b = gtk::ProgressBar::builder().fraction(share).css_classes(["usage"]).build();
        if share > 0.9 { b.add_css_class("full"); }
        b.set_tooltip_text(Some(&format!("{} used of {} ({:.0}%)", bytes(used), bytes(total), share * 100.0)));
        Some(b)
    }
    pub fn detail(&self) -> String {
        match self.usage() {
            Some((used, total)) => format!("{} free of {}", bytes(total - used), bytes(total)),
            None if self.size > 0 => format!("{} · select to open", bytes(self.size)),
            None => "Select to open".into(),
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn mounts_worth_showing() {
        let text = "/dev/sda3 / ext4 rw 0 0\n/dev/sda2 /boot/efi vfat rw 0 0\n/dev/sdb1 /home ext4 rw 0 0\n/dev/sdb1 /srv ext4 rw 0 0\ntmpfs /tmp tmpfs rw 0 0\n/dev/loop0 /run/live/rootfs squashfs ro 0 0\n/dev/sdc1 /my\\040data ext4 rw 0 0\n";
        assert_eq!(super::other_mounts(text), ["/home", "/my data"]);
        assert!(super::list()[0].usage().is_some_and(|(used, total)| used <= total));
    }
}
