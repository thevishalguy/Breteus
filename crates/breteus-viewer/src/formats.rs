//! Binary formats of Windows and macOS that no installed tool reads. Every number in a file may be wrong, so each access is checked.

pub type Facts = Vec<(String, String)>;
fn fact(k: &str, v: impl ToString) -> (String, String) { (k.into(), v.to_string()) }

fn u16le(d: &[u8], at: usize) -> Option<u16> { Some(u16::from_le_bytes(d.get(at..at.checked_add(2)?)?.try_into().ok()?)) }
fn u32le(d: &[u8], at: usize) -> Option<u32> { Some(u32::from_le_bytes(d.get(at..at.checked_add(4)?)?.try_into().ok()?)) }
fn u64le(d: &[u8], at: usize) -> Option<u64> { Some(u64::from_le_bytes(d.get(at..at.checked_add(8)?)?.try_into().ok()?)) }
fn u32be(d: &[u8], at: usize) -> Option<u32> { u32le(d, at).map(u32::swap_bytes) }
fn u16be(d: &[u8], at: usize) -> Option<u16> { u16le(d, at).map(u16::swap_bytes) }
/// UTF-16 up to a zero.
fn wide(d: &[u8], at: usize) -> String { String::from_utf16_lossy(&d.get(at..).unwrap_or_default().chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|u| *u != 0).take(2000).collect::<Vec<_>>()) }
fn narrow(d: &[u8], at: usize) -> String { d.get(at..).unwrap_or_default().iter().take_while(|b| **b != 0).take(2000).map(|b| breteus_ui::encoding::western(*b)).collect() }
pub fn when(seconds: i64) -> String { breteus_ui::gtk::glib::DateTime::from_unix_local(seconds).and_then(|t| t.format("%Y-%m-%d %H:%M:%S")).map(String::from).unwrap_or_default() }
/// Windows counts 100 ns steps since 1601.
fn filetime(t: u64) -> Option<String> { (t > 0).then(|| when((t / 10_000_000) as i64 - 11_644_473_600)) }

/// Windows shortcut.
pub fn shortcut(d: &[u8]) -> Option<Facts> {
    let flags = u32le(d, 0x14)?;
    let mut out = Facts::new();
    let mut at = 0x4c;
    if flags & 1 != 0 { at += u16le(d, at)? as usize + 2; }
    if flags & 2 != 0 {
        let info = d.get(at..)?;
        let has = u32le(info, 8)?;
        if has & 1 != 0 { out.push(fact("Opens", format!("{}{}", narrow(info, u32le(info, 16)? as usize), narrow(info, u32le(info, 24)? as usize)))); }
        else if has & 2 != 0 { let net = info.get(u32le(info, 20)? as usize..)?; out.push(fact("Opens", format!("{}\\{}", narrow(net, u32le(net, 8)? as usize), narrow(info, u32le(info, 24)? as usize)))); }
        at += u32le(info, 0)? as usize;
    }
    for (bit, title) in [(4, "Description"), (8, "Relative path"), (0x10, "Starts in"), (0x20, "Arguments"), (0x40, "Icon")] {
        if flags & bit == 0 { continue; }
        let n = u16le(d, at)? as usize;
        at += 2;
        let text = if flags & 0x80 != 0 { let t = d.get(at..at + 2 * n)?; at += 2 * n; String::from_utf16_lossy(&t.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()) }
            else { let t = d.get(at..at + n)?; at += n; t.iter().map(|b| *b as char).collect() };
        out.push(fact(title, text));
    }
    for (offset, title) in [(0x1c, "Target created"), (0x2c, "Target changed")] { if let Some(t) = u64le(d, offset).and_then(filetime) { out.push(fact(title, t)); } }
    out.push(fact("Target size", breteus_ui::bytes(u32le(d, 0x34)?.into())));
    Some(out)
}

/// Program Information File: settings for one DOS program.
pub fn pif(d: &[u8]) -> Option<Facts> {
    let text = |at: usize, n: usize| d.get(at..at + n).map(|b| b.iter().take_while(|b| **b != 0).map(|b| *b as char).collect::<String>().trim().to_string());
    Some(vec![fact("Title", text(0x02, 30)?), fact("Program", text(0x24, 63)?), fact("Starts in", text(0x65, 64)?), fact("Arguments", text(0xa5, 64)?), fact("Memory", format!("{} KB", u16le(d, 0x20)?))])
}

/// Event log of Windows XP and earlier: rows of time, source, number, kind and text.
pub fn old_events(d: &[u8], most: usize) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut at = 0;
    while let Some(i) = d.get(at..).and_then(|r| r.windows(4).position(|w| w == b"LfLe")) {
        at += i + 4;
        // The file's own header has the same mark, and is 48 bytes long.
        let Some(start) = at.checked_sub(8) else { continue };
        let Some(size) = u32le(d, start).map(|s| s as usize).filter(|s| *s > 56 && start + s <= d.len()) else { continue };
        let r = &d[start..start + size];
        let (Some(time), Some(id), Some(kind), Some(count), Some(first)) = (u32le(r, 12), u32le(r, 20), u16le(r, 24), u16le(r, 26), u32le(r, 36)) else { continue };
        let mut from = first as usize;
        let texts: Vec<String> = (0..count.min(64)).map(|_| { let t = wide(r, from); from += 2 * t.encode_utf16().count() + 2; t }).filter(|t| !t.is_empty()).collect();
        let kind = match kind { 1 => "Error", 2 => "Warning", 4 => "Information", 8 => "Success", 16 => "Failure", _ => "" };
        rows.push(vec![when(time.into()), wide(r, 56), (id & 0xffff).to_string(), kind.into(), texts.join(" · ")]);
        if rows.len() == most { break; }
    }
    rows
}

/// What a crash dump says about the crash.
pub fn dump(d: &[u8]) -> Option<(Facts, Vec<Vec<String>>)> {
    let machine = |m: u32| match m { 0x8664 | 9 => "64-bit (x64)".into(), 0x14c | 0 => "32-bit (x86)".into(), 0xaa64 | 12 => "ARM64".into(), m => format!("{m:#x}") };
    if d.starts_with(b"PAGEDU64") {
        let mut f = vec![fact("Kind", "Memory of the Windows kernel after a blue screen"), fact("Stop code", format!("{:#010X} {}", u32le(d, 0x38)?, stop_name(u32le(d, 0x38)?))), fact("Windows build", u32le(d, 12)?), fact("Processor", machine(u32le(d, 0x30)?)), fact("Processors", u32le(d, 0x34)?)];
        for i in 0..4 { f.push(fact(&format!("Parameter {}", i + 1), format!("{:#018x}", u64le(d, 0x40 + 8 * i)?))); }
        if let Some(t) = u64le(d, 0xfa8).and_then(filetime) { f.push(fact("Time", t)); }
        return Some((f, Vec::new()));
    }
    let mut facts = vec![fact("Kind", "Crash of one Windows program"), fact("Time", when(u32le(d, 20)?.into()))];
    let mut modules = Vec::new();
    for i in 0..u32le(d, 8)?.min(200) as usize {
        let entry = u32le(d, 12)? as usize + 12 * i;
        let at = u32le(d, entry + 8)? as usize;
        match u32le(d, entry)? {
            7 => { facts.push(fact("Windows", format!("{}.{} build {}", u32le(d, at + 8)?, u32le(d, at + 12)?, u32le(d, at + 16)?))); facts.push(fact("Processor", machine(u16le(d, at)?.into()))); }
            6 => { let code = u32le(d, at + 8)?; facts.push(fact("Reason", format!("{code:#010X} {}", match code { 0xC0000005 => "access violation", 0xC00000FD => "stack overflow", 0xC0000094 => "division by zero", 0x80000003 => "breakpoint", 0xC0000409 => "fail fast", _ => "" }))); facts.push(fact("Address", format!("{:#x}", u64le(d, at + 24)?))); }
            4 => for n in 0..u32le(d, at)?.min(2000) as usize {
                let m = at + 4 + 108 * n;
                modules.push(vec![wide(d, u32le(d, m + 20)? as usize + 4), breteus_ui::bytes(u32le(d, m + 8)?.into()), format!("{:#x}", u64le(d, m)?)]);
            },
            _ => {}
        }
    }
    Some((facts, modules))
}
fn stop_name(code: u32) -> &'static str {
    match code { 0x0A => "IRQL_NOT_LESS_OR_EQUAL", 0x1E => "KMODE_EXCEPTION_NOT_HANDLED", 0x3B => "SYSTEM_SERVICE_EXCEPTION", 0x50 => "PAGE_FAULT_IN_NONPAGED_AREA", 0x7B => "INACCESSIBLE_BOOT_DEVICE", 0x7E => "SYSTEM_THREAD_EXCEPTION_NOT_HANDLED", 0x9F => "DRIVER_POWER_STATE_FAILURE",
        0xD1 => "DRIVER_IRQL_NOT_LESS_OR_EQUAL", 0xEF => "CRITICAL_PROCESS_DIED", 0x101 => "CLOCK_WATCHDOG_TIMEOUT", 0x116 => "VIDEO_TDR_FAILURE", 0x124 => "WHEA_UNCORRECTABLE_ERROR", 0x133 => "DPC_WATCHDOG_VIOLATION", 0x139 => "KERNEL_SECURITY_CHECK_FAILURE", 0x1A => "MEMORY_MANAGEMENT", _ => "" }
}

/// Permissions to draw on X11 screens: which computer, which screen, which method. The keys themselves stay out.
pub fn xauthority(d: &[u8]) -> Option<Vec<Vec<String>>> {
    let (mut at, mut rows) = (0, Vec::new());
    while at < d.len() {
        let family = u16be(d, at)?;
        at += 2;
        let mut part = || { let n = u16be(d, at)? as usize; let p = d.get(at + 2..at + 2 + n)?; at += 2 + n; Some(p) };
        let (host, screen, method) = (part()?, part()?, part()?);
        part()?;
        let host = if family == 0 && host.len() == 4 { host.iter().map(u8::to_string).collect::<Vec<_>>().join(".") } else { String::from_utf8_lossy(host).into() };
        rows.push(vec![host, String::from_utf8_lossy(screen).into(), String::from_utf8_lossy(method).into()]);
    }
    Some(rows)
}

/// Windows code page: its number and, for single-byte ones, the characters above ASCII.
pub fn code_page(d: &[u8]) -> Option<(Facts, String)> {
    let words = u16le(d, 0)? as usize;
    let (page, most) = (u16le(d, 2)?, u16le(d, 4)?);
    if words != 13 || !(1..=4).contains(&most) { return None; }
    let facts = vec![fact("Code page", page), fact("Bytes per character", if most == 1 { "1".into() } else { format!("1 to {most}") })];
    let table = 2 * words + 2;
    let text = if most > 1 { String::new() } else {
        (8..16).map(|row| { let line: String = (0..16).map(|c| { let c = u16le(d, table + 2 * (row * 16 + c)).and_then(|u| char::from_u32(u.into())).unwrap_or(' '); format!(" {}", if c.is_control() { '·' } else { c }) }).collect(); format!("{:02X} {line}\n", row * 16) }).collect()
    };
    Some((facts, text))
}

/// Finder's notes about a folder: item, what is noted, value.
pub fn ds_store(d: &[u8]) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut at = 0;
    while at + 16 < d.len() {
        let row = (|| {
            let n = u32be(d, at)? as usize;
            if !(1..=255).contains(&n) { return None; }
            let name: Vec<u16> = d.get(at + 4..at + 4 + 2 * n)?.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
            let name = String::from_utf16(&name).ok().filter(|t| !t.chars().any(char::is_control))?;
            let rest = at + 4 + 2 * n;
            let (what, kind) = (d.get(rest..rest + 4)?, d.get(rest + 4..rest + 8)?);
            if !what.iter().all(u8::is_ascii_alphanumeric) { return None; }
            let v = rest + 8;
            let (value, size) = match kind {
                b"bool" => ((*d.get(v)? != 0).to_string(), 1), b"long" | b"shor" => (u32be(d, v)?.to_string(), 4), b"type" => (String::from_utf8_lossy(d.get(v..v + 4)?).into(), 4), b"comp" | b"dutc" => (((u32be(d, v)? as u64) << 32 | u32be(d, v + 4)? as u64).to_string(), 8),
                b"ustr" => { let n = u32be(d, v)? as usize; (String::from_utf16_lossy(&d.get(v + 4..v + 4 + 2 * n)?.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect::<Vec<_>>()), 4 + 2 * n) }
                b"blob" => { let n = u32be(d, v)? as usize; let b = d.get(v + 4..v + 4 + n)?; (if what == b"Iloc" { format!("{}, {}", u32be(b, 0)?, u32be(b, 4)?) } else { breteus_ui::bytes(n as u64) }, 4 + n) }
                _ => return None,
            };
            let what = match what { b"Iloc" => "Icon position", b"bwsp" => "Window", b"vSrn" => "View version", b"icvp" | b"icvo" => "Icon view", b"lsvp" | b"lsvo" | b"lsvC" => "List view", b"cmmt" => "Comment", b"dilc" => "Desktop position", b"BKGD" => "Background", b"modD" | b"moDD" => "Changed", b"lg1S" | b"logS" => "Size", b"ph1S" | b"phyS" => "Size on disk", b"vstl" => "View style", w => std::str::from_utf8(w).ok()? };
            Some((vec![name, what.to_string(), value], v + size))
        })();
        match row { Some((r, next)) => { rows.push(r); at = next; } None => at += 1 }
    }
    rows
}

/// macOS Bill of Materials: path, size, owner, rights.
pub fn bill(d: &[u8]) -> Option<Vec<Vec<String>>> {
    let (index, vars) = (u32be(d, 16)? as usize, u32be(d, 24)? as usize);
    let block = |n: u32| { let at = index + 4 + 8 * n as usize; let (from, size) = (u32be(d, at)? as usize, u32be(d, at + 4)? as usize); d.get(from..from.checked_add(size)?) };
    let mut at = vars + 4;
    let mut paths = None;
    for _ in 0..u32be(d, vars)?.min(100) { let n = *d.get(at + 4)? as usize; if d.get(at + 5..at + 5 + n)? == b"Paths" { paths = Some(u32be(d, at)?); } at += 5 + n; }
    let tree = block(paths?)?;
    let mut page = block(u32be(tree, 8)?)?;
    // Down to the first leaf, then along the leaves.
    for _ in 0..32 { if u16be(page, 0)? != 0 { break; } page = block(u32be(page, 12)?)?; }
    let mut names: std::collections::HashMap<u32, String> = Default::default();
    let mut rows = Vec::new();
    for _ in 0..100_000 {
        for i in 0..u16be(page, 2)? as usize {
            let (info, file) = (block(u32be(page, 12 + 8 * i)?)?, block(u32be(page, 16 + 8 * i)?)?);
            let (parent, name) = (u32be(file, 0)?, narrow(file, 4));
            let full = match names.get(&parent) { Some(p) => format!("{p}/{name}"), None => name };
            names.insert(u32be(info, 0)?, full.clone());
            let about = block(u32be(info, 4)?)?;
            let folder = *about.first()? == 2;
            rows.push(vec![full, if folder { "Folder".into() } else { breteus_ui::bytes(u32be(about, 18)?.into()) }, format!("{}:{}", u32be(about, 6)?, u32be(about, 10)?), format!("{:o}", u16be(about, 4)? & 0o7777)]);
        }
        match u32be(page, 4)? { 0 => break, next => page = block(next)? }
    }
    Some(rows)
}

/// The single pictures of an animated Windows cursor, each a complete cursor file.
pub fn cursor_frames(d: &[u8]) -> Vec<Vec<u8>> {
    let mut frames = Vec::new();
    let mut at = 12;
    while let Some(size) = u32le(d, at + 4).map(|s| s as usize) {
        let Some(id) = d.get(at..at + 4) else { break };
        if id == b"LIST" { at += 12; continue; }
        if id == b"icon" && let Some(f) = d.get(at + 8..at + 8 + size) { frames.push(f.to_vec()); }
        at = at.saturating_add(8 + size + size % 2);
    }
    frames
}

/// Unpack an Apple sparse image, which 7-Zip does not know, into the plain disk that it stands for.
pub fn sparse_image(d: &[u8], out: &mut (impl std::io::Write + std::io::Seek)) -> Result<(), String> {
    let bad = || "The sparse image is damaged.".to_string();
    let band = u32be(d, 8).filter(|b| (1..=65536).contains(b)).ok_or_else(bad)? as usize * 512;
    let sectors = u32be(d, 16).ok_or_else(bad)? as u64;
    for n in 0.. {
        // Which band of the disk the nth stored one is, counted from 1.
        let (from, place) = (4096 + n * band, u32be(d, 64 + 4 * n).filter(|_| 64 + 4 * n < 4096).unwrap_or(0) as u64);
        if place == 0 { break; }
        let data = d.get(from..(from + band).min(d.len())).ok_or_else(bad)?;
        out.seek(std::io::SeekFrom::Start((place - 1) * band as u64)).and_then(|_| out.write_all(data)).map_err(|e| e.to_string())?;
    }
    let end = out.seek(std::io::SeekFrom::End(0)).map_err(|e| e.to_string())?;
    if end < sectors * 512 { out.seek(std::io::SeekFrom::Start(sectors * 512 - 1)).and_then(|_| out.write_all(&[0])).map_err(|e| e.to_string())?; }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn damaged_files_do_not_stop_it() {
        // Every reader, on nothing, on noise, and on a cut header.
        let noise: Vec<u8> = (0..4000u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8).collect();
        let marks: [&[u8]; 6] = [b"L\0\0\0", b"MDMP", b"PAGEDU64", b"BOMStore", b"LfLeLfLe", b"RIFF\0\0\0\0ACONLIST"];
        for data in [Vec::new(), noise.clone(), vec![0xff; 300]].into_iter().chain(marks.iter().map(|m| [m, &noise[..]].concat())).chain(marks.iter().map(|m| m.to_vec())) {
            let _ = (xauthority(&data), shortcut(&data), pif(&data), old_events(&data, 9), dump(&data), code_page(&data), ds_store(&data), bill(&data), cursor_frames(&data));
            let _ = sparse_image(&data[..data.len().min(100)], &mut std::io::Cursor::new(Vec::new()));
        }
    }

    #[test]
    fn shortcuts() {
        let mut d = vec![0u8; 0x4c];
        d[0x14] = 0x80 | 0x20;
        d.extend([3, 0]);
        d.extend("/x é".encode_utf16().take(3).flat_map(u16::to_le_bytes));
        assert_eq!(shortcut(&d).unwrap()[0], fact("Arguments", "/x "));
    }

    #[test]
    fn finder_notes() {
        let mut d = b"\0\0\0\x01Bud1\0\0".to_vec();
        d.extend([0, 0, 0, 3]);
        d.extend("a.b".encode_utf16().flat_map(u16::to_be_bytes));
        d.extend(b"Ilocblob\0\0\0\x10\0\0\0\x40\0\0\0\x80\xff\xff\xff\xff\xff\xff\0\0");
        d.extend([0; 20]);
        assert_eq!(ds_store(&d), [["a.b", "Icon position", "64, 128"]]);
    }

    #[test]
    fn animated_cursors() {
        let mut d = b"RIFF\0\0\0\0ACONanih\x02\0\0\0xxLIST\0\0\0\0fram".to_vec();
        d.extend(b"icon\x03\0\0\0abc\0icon\x02\0\0\0de");
        assert_eq!(cursor_frames(&d), [b"abc".to_vec(), b"de".to_vec()]);
    }

    #[test]
    fn sparse_images() {
        let mut d = b"sprs\0\0\0\x03\0\0\0\x01\0\0\0\x01\0\0\0\x03".to_vec();
        d.resize(64, 0);
        d.extend([0, 0, 0, 3, 0, 0, 0, 1]);
        d.resize(4096, 0);
        d.extend([7; 512]);
        d.extend([9; 512]);
        let mut out = std::io::Cursor::new(Vec::new());
        sparse_image(&d, &mut out).unwrap();
        let out = out.into_inner();
        assert_eq!((out.len(), out[0], out[512], out[1024]), (1536, 9, 0, 7));
    }
}
