//! Readings from /proc and /sys, turned into rates between two samples.
use crate::{Point, TOP};
use std::{collections::HashMap, fs, path::Path, time::Instant};

#[derive(Clone)]
pub struct Process { pub pid: i32, pub start: u64, pub name: String, pub user: String, pub state: char, pub cpu: f64, pub memory: u64, pub disk: Option<u64>, pub graphical: bool }
impl Process {
    pub fn status(&self) -> &'static str {
        match self.state { 'R' => "Running", 'D' => "Waiting for disk", 'T' | 't' => "Stopped", 'Z' => "Zombie", 'I' => "Idle", _ => "Sleeping" }
    }
}
pub struct Gpu { pub busy: f64, pub memory: Option<(u64, u64)> }
#[derive(Default)]
pub struct Snapshot {
    pub processes: Vec<Process>, pub cpu: f64, pub cores: Vec<f64>, pub mem_used: u64, pub mem_total: u64, pub swap_used: u64, pub swap_total: u64,
    pub disk_read: u64, pub disk_write: u64, pub net_down: u64, pub net_up: u64, pub gpu: Option<Gpu>,
}

impl Snapshot {
    /// What the history keeps: the totals, and the processes that used the most.
    pub fn point(&self, time: i64) -> Point {
        let mut top: Vec<&Process> = self.processes.iter().collect();
        top.sort_by(|a, b| b.cpu.total_cmp(&a.cpu));
        let mut large = top.clone();
        large.sort_by_key(|p| std::cmp::Reverse(p.memory));
        top.truncate(TOP);
        for p in large.into_iter().take(TOP) { if !top.iter().any(|t| t.pid == p.pid) { top.push(p); } }
        Point { time, cpu: self.cpu as f32, mem_used: self.mem_used, mem_total: self.mem_total, swap_used: self.swap_used, swap_total: self.swap_total, disk_read: self.disk_read, disk_write: self.disk_write,
            net_down: self.net_down, net_up: self.net_up, gpu: self.gpu.as_ref().map(|g| g.busy as f32), top: top.into_iter().map(|p| (p.name.clone(), p.cpu as f32, p.memory)).collect() }
    }
}

pub struct Sampler { at: Instant, cpu: Vec<(u64, u64)>, ticks: HashMap<(i32, u64), (u64, Option<u64>)>, disk: (u64, u64), net: (u64, u64), users: HashMap<u32, String>, page: u64, hz: f64, nvidia: bool }

pub struct Stat { pub name: String, pub state: char, pub ticks: u64, pub start: u64, pub rss: u64 }
/// Parse /proc/PID/stat; the name is in parentheses and may contain spaces or parentheses.
pub fn parse_stat(text: &str) -> Option<Stat> {
    let (open, close) = (text.find('(')?, text.rfind(')')?);
    let f: Vec<&str> = text.get(close + 2..)?.split_ascii_whitespace().collect();
    let n = |i: usize| f.get(i)?.parse::<u64>().ok();
    Some(Stat { name: text[open + 1..close].into(), state: f.first()?.chars().next()?, ticks: n(11)? + n(12)?, start: n(19)?, rss: n(21)? })
}
pub fn start_of(pid: i32) -> Option<u64> { parse_stat(&fs::read_to_string(format!("/proc/{pid}/stat")).ok()?).map(|s| s.start) }

/// (busy, total) jiffies for the whole machine, then each core.
pub fn parse_cpu(text: &str) -> Vec<(u64, u64)> {
    text.lines().take_while(|l| l.starts_with("cpu")).map(|l| {
        let v: Vec<u64> = l.split_ascii_whitespace().skip(1).take(8).filter_map(|x| x.parse().ok()).collect();
        let total: u64 = v.iter().sum();
        (total - v.get(3).unwrap_or(&0) - v.get(4).unwrap_or(&0), total)
    }).collect()
}

fn disks() -> (u64, u64) {
    // Whole physical disks only: partitions and stacked devices would count the same bytes twice.
    fs::read_to_string("/proc/diskstats").unwrap_or_default().lines().filter_map(|l| {
        let f: Vec<&str> = l.split_ascii_whitespace().collect();
        Path::new("/sys/block").join(f.get(2)?).join("device").exists().then_some(())?;
        Some((f.get(5)?.parse::<u64>().ok()? * 512, f.get(9)?.parse::<u64>().ok()? * 512))
    }).fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1))
}
fn networks() -> (u64, u64) {
    fs::read_dir("/sys/class/net").into_iter().flatten().flatten().filter(|e| e.path().join("device").exists()).fold((0, 0), |a, e| {
        let n = |f: &str| fs::read_to_string(e.path().join("statistics").join(f)).ok().and_then(|t| t.trim().parse::<u64>().ok()).unwrap_or(0);
        (a.0 + n("rx_bytes"), a.1 + n("tx_bytes"))
    })
}

impl Sampler {
    #[allow(clippy::new_without_default)] // it measures for a moment, which nobody expects of a default
    pub fn new() -> Self {
        let users = fs::read_to_string("/etc/passwd").unwrap_or_default().lines()
            .filter_map(|l| { let f: Vec<&str> = l.split(':').collect(); Some((f.get(2)?.parse().ok()?, f[0].to_string())) }).collect();
        // SAFETY: sysconf only reads constants.
        let (page, hz) = unsafe { (libc::sysconf(libc::_SC_PAGESIZE) as u64, libc::sysconf(libc::_SC_CLK_TCK) as f64) };
        let mut s = Self { at: Instant::now(), cpu: Vec::new(), ticks: HashMap::new(), disk: disks(), net: networks(), users, page, hz, nvidia: Path::new("/proc/driver/nvidia/version").exists() };
        s.sample();
        std::thread::sleep(std::time::Duration::from_millis(200));
        s
    }

    /// Everything but the processes, which take most of the time.
    pub fn totals(&mut self) -> Snapshot { self.measure().0 }

    /// The figures, and the seconds since the last ones.
    fn measure(&mut self) -> (Snapshot, f64) {
        let secs = self.at.elapsed().as_secs_f64().max(0.05);
        self.at = Instant::now();
        let rate = |new: u64, old: u64| (new.saturating_sub(old) as f64 / secs) as u64;
        let mut out = Snapshot::default();

        let cpu = parse_cpu(&fs::read_to_string("/proc/stat").unwrap_or_default());
        let mut load = cpu.iter().zip(self.cpu.iter().chain(std::iter::repeat(&(0, 0)))).map(|(n, o)| {
            let total = n.1.saturating_sub(o.1);
            if total == 0 { 0.0 } else { n.0.saturating_sub(o.0) as f64 * 100.0 / total as f64 }
        });
        out.cpu = load.next().unwrap_or(0.0);
        out.cores = load.collect();
        self.cpu = cpu;

        let mem: HashMap<String, u64> = fs::read_to_string("/proc/meminfo").unwrap_or_default().lines()
            .filter_map(|l| { let (k, v) = l.split_once(':')?; Some((k.into(), v.trim().split(' ').next()?.parse::<u64>().ok()? * 1024)) }).collect();
        let m = |k: &str| mem.get(k).copied().unwrap_or(0);
        (out.mem_total, out.mem_used) = (m("MemTotal"), m("MemTotal").saturating_sub(m("MemAvailable")));
        (out.swap_total, out.swap_used) = (m("SwapTotal"), m("SwapTotal").saturating_sub(m("SwapFree")));

        let (disk, net) = (disks(), networks());
        (out.disk_read, out.disk_write) = (rate(disk.0, self.disk.0), rate(disk.1, self.disk.1));
        (out.net_down, out.net_up) = (rate(net.0, self.net.0), rate(net.1, self.net.1));
        (self.disk, self.net) = (disk, net);
        out.gpu = self.gpu();
        (out, secs)
    }

    pub fn sample(&mut self) -> Snapshot {
        let (mut out, secs) = self.measure();
        let rate = |new: u64, old: u64| (new.saturating_sub(old) as f64 / secs) as u64;
        let mut ticks = HashMap::new();
        for e in fs::read_dir("/proc").into_iter().flatten().flatten() {
            let Some(pid) = e.file_name().to_str().and_then(|n| n.parse::<i32>().ok()) else { continue };
            let dir = e.path();
            // A process can end between listing and reading; skip it then.
            let Some(st) = fs::read_to_string(dir.join("stat")).ok().and_then(|t| parse_stat(&t)) else { continue };
            let uid = fs::metadata(&dir).map(|m| std::os::unix::fs::MetadataExt::uid(&m)).unwrap_or(u32::MAX);
            // Readable only for the user's own processes.
            let io = fs::read_to_string(dir.join("io")).ok().map(|t| t.lines().filter(|l| l.starts_with("read_bytes") || l.starts_with("write_bytes")).filter_map(|l| l.split(' ').nth(1)?.parse::<u64>().ok()).sum::<u64>());
            let old = self.ticks.get(&(pid, st.start));
            let graphical = uid >= 1000 && fs::read_to_string(dir.join("cgroup")).is_ok_and(|c| !c.contains("breteus-shell.service/") && (c.contains("app") || c.contains("session")));
            out.processes.push(Process {
                pid, start: st.start, state: st.state, user: self.users.get(&uid).cloned().unwrap_or_else(|| uid.to_string()),
                cpu: old.map_or(0.0, |o| st.ticks.saturating_sub(o.0) as f64 / self.hz / secs * 100.0),
                memory: st.rss * self.page, disk: io.map(|n| old.and_then(|o| o.1).map_or(0, |o| rate(n, o))), graphical, name: st.name,
            });
            ticks.insert((pid, st.start), (st.ticks, io));
        }
        self.ticks = ticks;
        out
    }

    fn gpu(&self) -> Option<Gpu> {
        for e in fs::read_dir("/sys/class/drm").ok()?.flatten() {
            let d = e.path().join("device");
            let n = |f: &str| fs::read_to_string(d.join(f)).ok()?.trim().parse::<u64>().ok();
            if let Some(busy) = n("gpu_busy_percent") { return Some(Gpu { busy: busy as f64, memory: n("mem_info_vram_used").zip(n("mem_info_vram_total")) }); }
        }
        if !self.nvidia { return None; }
        let out = std::process::Command::new("nvidia-smi").args(["--query-gpu=utilization.gpu,memory.used,memory.total", "--format=csv,noheader,nounits"]).output().ok()?;
        let out = String::from_utf8_lossy(&out.stdout);
        let v: Vec<f64> = out.lines().next()?.split(',').filter_map(|x| x.trim().parse().ok()).collect();
        Some(Gpu { busy: *v.first()?, memory: Some(((*v.get(1)? * 1048576.0) as u64, (*v.get(2)? * 1048576.0) as u64)) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stat_with_awkward_name() {
        let s = parse_stat("42 (we (i) rd) S 1 42 42 0 -1 4194304 1 2 3 4 70 30 0 0 20 0 1 0 9999 1000 25 18446744073709551615").unwrap();
        assert_eq!((s.name.as_str(), s.state, s.ticks, s.start, s.rss), ("we (i) rd", 'S', 100, 9999, 25));
    }

    #[test]
    fn cpu_excludes_idle_and_iowait() {
        assert_eq!(parse_cpu("cpu  10 0 10 70 10 0 0 0 0 0\ncpu0 1 1 1 1 1 0 0 0\nintr 5"), vec![(20, 100), (3, 5)]);
    }

    #[test]
    fn samples_this_machine() {
        let snap = Sampler::new().sample();
        assert!(snap.mem_total > 0 && !snap.cores.is_empty());
        assert!(snap.processes.iter().any(|p| p.pid == std::process::id() as i32));
        let point = snap.point(5);
        assert!((1..=2 * TOP).contains(&point.top.len()) && point.mem_total == snap.mem_total);
    }
}
