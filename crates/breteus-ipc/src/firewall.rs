//! What the firewall page shows, and the translation between its rules and ufw's.
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Rule {
    pub allow: bool,
    pub incoming: bool,
    /// `22`, `80,443` or `6000:6010`; empty means every port.
    pub ports: String,
    /// `tcp`, `udp` or empty for both.
    pub protocol: String,
    /// The other computer: an address or a network such as `192.168.1.0/24`; empty means any.
    pub address: String,
    pub name: String,
}

/// A program that waits for connections.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Listener { pub program: String, pub port: u16, pub protocol: String, pub local: bool }

/// Connections that the firewall refused, the same ones counted together.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Blocked { pub time: i64, pub incoming: bool, pub address: String, pub port: u16, pub protocol: String, pub count: u32 }

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Firewall {
    pub enabled: bool, pub allow_incoming: bool, pub allow_outgoing: bool, pub logging: bool,
    /// ufw's own words, which also remove the rule, and what they mean. The first match decides.
    pub rules: Vec<(String, Rule)>,
    pub listening: Vec<Listener>, pub blocked: Vec<Blocked>,
}

impl Firewall {
    /// Whether other computers get through to a port.
    pub fn reachable(&self, l: &Listener) -> bool {
        if l.local { return false; }
        if !self.enabled { return true; }
        // Rules for traffic that passes through, and for Android's own network, let no other computer in.
        let here = self.rules.iter().filter(|(line, _)| !line.starts_with("route ") && !line.contains(" on waydroid0"));
        here.map(|r| &r.1).find(|r| r.incoming && (r.protocol.is_empty() || r.protocol == l.protocol) && covers(&r.ports, l.port) && (r.allow || r.address.is_empty())).map_or(self.allow_incoming, |r| r.allow)
    }
}

fn covers(ports: &str, port: u16) -> bool {
    ports.is_empty() || ports.split(',').any(|p| match p.split_once(':') { Some((a, b)) => a.parse().is_ok_and(|a: u16| a <= port) && b.parse().is_ok_and(|b: u16| port <= b), None => p.parse() == Ok(port) })
}

impl Rule {
    pub fn check(&self) -> Result<(), &'static str> {
        let port = |p: &str| p.parse::<u16>().ok().filter(|p| *p > 0);
        let range = |p: &str| match p.split_once(':') { Some((a, b)) => port(a).zip(port(b)).is_some_and(|(a, b)| a < b), None => port(p).is_some() };
        if !self.ports.is_empty() && (self.ports.split(',').count() > 15 || !self.ports.split(',').all(range)) { return Err("Write ports as 80, or 80,443, or 6000:6010."); }
        if !["", "tcp", "udp"].contains(&self.protocol.as_str()) { return Err("Unknown protocol"); }
        let (host, bits) = self.address.split_once('/').unwrap_or((&self.address, ""));
        let ip = host.parse::<std::net::IpAddr>();
        let most = if ip.as_ref().is_ok_and(|i| i.is_ipv6()) { 128 } else { 32 };
        if !self.address.is_empty() && (ip.is_err() || self.address.contains('/') && !bits.parse::<u8>().is_ok_and(|b| b <= most)) { return Err("Write the address as 192.168.1.20 or 192.168.1.0/24."); }
        if self.ports.is_empty() && self.address.is_empty() { return Err("Give a port or an address. To change everything at once, use the switches above."); }
        if self.name.chars().count() > 40 || !self.name.chars().all(|c| c.is_alphanumeric() || " -_.()".contains(c)) { return Err("Use up to 40 letters, digits and spaces in the name."); }
        Ok(())
    }

    /// Arguments for ufw, one list for each protocol it needs separately. New rules go first, so that the latest decision counts.
    pub fn commands(&self) -> Vec<Vec<String>> {
        let several = self.ports.contains([',', ':']);
        let protocols: &[&str] = match self.protocol.as_str() { "" if several => &["tcp", "udp"], "" => &[""], "tcp" => &["tcp"], _ => &["udp"] };
        protocols.iter().map(|proto| {
            let mut a: Vec<&str> = vec!["prepend", if self.allow { "allow" } else { "deny" }, if self.incoming { "in" } else { "out" }];
            if !proto.is_empty() { a.extend(["proto", proto]); }
            let other = if self.address.is_empty() { "any" } else { &self.address };
            // Incoming: from them to our port. Outgoing: to their port.
            if self.incoming { a.extend(["from", other, "to", "any"]); } else { a.extend(["to", other]); }
            if !self.ports.is_empty() { a.extend(["port", &self.ports]); }
            if !self.name.is_empty() { a.extend(["comment", &self.name]); }
            a.into_iter().map(String::from).collect()
        }).collect()
    }

    /// From a line of `ufw show added`, without its leading `ufw`.
    pub fn parse(line: &str) -> Option<Self> {
        let (rule, comment) = line.split_once(" comment '").map_or((line, ""), |(r, c)| (r, c.trim_end_matches('\'')));
        let mut words = rule.split_whitespace().peekable();
        let mut r = Rule { incoming: true, name: comment.into(), ..Self::default() };
        r.allow = match words.next()? { "allow" | "limit" => true, "deny" | "reject" => false, _ => return None };
        if let Some(d) = words.next_if(|w| ["in", "out"].contains(w)) { r.incoming = d == "in"; }
        while let Some(word) = words.next() {
            match word {
                "from" | "to" => { let a = words.next()?; if a != "any" { r.address = a.into(); } }
                "port" => r.ports = words.next()?.into(),
                "proto" => r.protocol = words.next()?.into(),
                "on" | "app" | "log" | "log-all" => return None,
                short => { let (p, proto) = short.split_once('/').unwrap_or((short, "")); r.ports = p.into(); r.protocol = proto.into(); }
            }
        }
        Some(r)
    }

    /// What can be said about a line that `parse` does not understand, such as a rule for one network only.
    pub fn rough(line: &str) -> Self {
        let after = |mark: &str| line.split_once(mark).and_then(|p| p.1.split_whitespace().next()).unwrap_or_default();
        let network = after(" on ");
        Rule {
            name: line.split_once(" comment '").map_or(line, |c| c.1.trim_end_matches('\'')).into(),
            allow: line.split_whitespace().any(|w| w == "allow"), incoming: !line.contains(" out "), ports: after(" port ").into(), protocol: after(" proto ").into(),
            address: if network.is_empty() { String::new() } else { format!("network {network}") },
        }
    }
}

/// Arguments for ufw that take a rule away, from its line in `ufw show added`. Forwarding rules want their first word in front.
pub fn removal(line: &str) -> Vec<&str> {
    let rule = line.split(" comment '").next().unwrap_or_default();
    let (first, rest) = rule.strip_prefix("route ").map_or((&["--force", "delete"][..], rule), |r| (&["--force", "route", "delete"], r));
    first.iter().copied().chain(rest.split_whitespace()).collect()
}

/// From `ss -Htulnp`. A program often waits on IPv4 and IPv6; that is one entry.
pub fn listeners(text: &str) -> Vec<Listener> {
    let mut out: Vec<Listener> = Vec::new();
    for line in text.lines() {
        let f: Vec<&str> = line.split_whitespace().collect();
        let Some((host, port)) = f.get(4).and_then(|a| a.rsplit_once(':')) else { continue };
        let Ok(port) = port.parse() else { continue };
        let host = host.split('%').next().unwrap_or(host);
        let local = host.starts_with("127.") || host == "[::1]";
        let program = line.split_once("((\"").and_then(|p| p.1.split('"').next()).unwrap_or("The system").to_string();
        match out.iter_mut().find(|l| l.port == port && l.protocol == f[0] && l.program == program) {
            Some(l) => l.local &= local,
            None => out.push(Listener { program, port, protocol: f[0].into(), local }),
        }
    }
    out.sort_by(|a, b| (a.local, a.port).cmp(&(b.local, b.port)));
    out
}

/// From the kernel's log with Unix times; the newest first.
pub fn blocked(text: &str) -> Vec<Blocked> {
    let mut out: Vec<Blocked> = Vec::new();
    for line in text.lines().rev().filter(|l| l.contains("[UFW BLOCK]")) {
        let field = |k: &str| line.split_whitespace().find_map(|w| w.strip_prefix(k)?.strip_prefix('=')).unwrap_or_default();
        let incoming = !field("IN").is_empty();
        let b = Blocked { time: line.split(['.', ' ']).next().and_then(|t| t.parse().ok()).unwrap_or(0), incoming, address: field(if incoming { "SRC" } else { "DST" }).into(), port: field("DPT").parse().unwrap_or(0), protocol: field("PROTO").to_lowercase(), count: 1 };
        match out.iter_mut().find(|o| (o.incoming, &o.address, o.port, &o.protocol) == (b.incoming, &b.address, b.port, &b.protocol)) { Some(o) => o.count += 1, None => out.push(b) }
    }
    out.truncate(20);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_survive_ufw() {
        let r = Rule { allow: true, incoming: true, ports: "22".into(), protocol: "tcp".into(), address: "192.168.1.0/24".into(), name: "SSH at home".into() };
        assert_eq!(r.commands(), [["prepend", "allow", "in", "proto", "tcp", "from", "192.168.1.0/24", "to", "any", "port", "22", "comment", "SSH at home"].map(String::from).to_vec()]);
        assert_eq!(Rule::parse("allow from 192.168.1.0/24 to any port 22 proto tcp comment 'SSH at home'"), Some(r));
        assert_eq!(Rule::parse("deny out 25/tcp").map(|r| (r.allow, r.incoming, r.ports, r.protocol)), Some((false, false, "25".into(), "tcp".into())));
        assert_eq!(Rule::parse("allow in on eth0"), None);
        // ufw wants a protocol with ranges and lists.
        assert_eq!(Rule { ports: "80,443".into(), ..Rule::default() }.commands().len(), 2);
    }

    #[test]
    fn rules_for_one_network() {
        let line = "route allow in on waydroid0 comment 'Network for Android'";
        assert_eq!(removal(line), ["--force", "route", "delete", "allow", "in", "on", "waydroid0"]);
        assert_eq!(removal("allow 22/tcp"), ["--force", "delete", "allow", "22/tcp"]);
        let r = Rule::rough(line);
        assert_eq!((r.name.as_str(), r.address.as_str(), r.ports.as_str(), r.allow, r.incoming), ("Network for Android", "network waydroid0", "", true, true));
        assert_eq!(Rule::rough("allow in on waydroid0 to any port 67 proto udp").ports, "67");
        // It opens nothing to other computers.
        let l = Listener { program: "x".into(), port: 8000, protocol: "tcp".into(), local: false };
        assert!(!Firewall { enabled: true, rules: vec![(line.into(), r)], ..Firewall::default() }.reachable(&l));
    }

    #[test]
    fn refuses_what_is_not_a_rule() {
        let r = |ports: &str, address: &str, name: &str| Rule { ports: ports.into(), address: address.into(), name: name.into(), ..Rule::default() }.check().is_ok();
        assert!(r("22", "", "") && r("80,443", "", "Web (all)") && r("6000:6010", "10.0.0.0/8", "") && r("", "fe80::1/64", ""));
        for bad in [("", "", ""), ("0", "", ""), ("70000", "", ""), ("90:80", "", ""), ("22 or", "", ""), ("22", "home", ""), ("22", "1.2.3.4/33", ""), ("22", "", "a'b"), ("22", "", "--x;")] { assert!(!r(bad.0, bad.1, bad.2), "{bad:?}"); }
    }

    #[test]
    fn who_is_reachable() {
        let list = listeners("tcp LISTEN 0 4096 127.0.0.53%lo:53 0.0.0.0:* users:((\"systemd-resolve\",pid=1,fd=1))\ntcp LISTEN 0 5 0.0.0.0:8000 0.0.0.0:* users:((\"python3\",pid=9,fd=3))\ntcp LISTEN 0 5 [::]:8000 [::]:* users:((\"python3\",pid=9,fd=4))\nudp UNCONN 0 0 0.0.0.0:5353 0.0.0.0:*");
        assert_eq!(list.iter().map(|l| (l.program.as_str(), l.port, l.local)).collect::<Vec<_>>(), [("The system", 5353, false), ("python3", 8000, false), ("systemd-resolve", 53, true)]);
        let mut f = Firewall { enabled: true, ..Firewall::default() };
        assert!(!f.reachable(&list[1]));
        f.rules.push((String::new(), Rule { allow: true, incoming: true, ports: "7000:8000".into(), ..Rule::default() }));
        assert!(f.reachable(&list[1]) && !f.reachable(&list[0]));
        f.rules.insert(0, (String::new(), Rule { allow: false, incoming: true, ports: "8000".into(), ..Rule::default() }));
        assert!(!f.reachable(&list[1]));
        f.enabled = false;
        assert!(f.reachable(&list[1]) && !f.reachable(&list[2]));
    }

    #[test]
    fn counts_refused_connections() {
        let line = |t: i64, p: u16| format!("{t}.5 breteus kernel: [UFW BLOCK] IN=eth0 OUT= MAC=aa SRC=10.0.2.2 DST=10.0.2.15 LEN=44 PROTO=TCP SPT=5 DPT={p} WINDOW=1");
        let b = blocked(&[line(1, 22), line(2, 80), line(3, 22)].join("\n"));
        assert_eq!(b.iter().map(|b| (b.time, b.port, b.count)).collect::<Vec<_>>(), [(3, 22, 2), (2, 80, 1)]);
    }
}
