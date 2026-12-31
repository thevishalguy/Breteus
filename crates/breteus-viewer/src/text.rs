//! Turning bytes into text: readable strings inside other files, bytes, and the text formats that need more than showing.
use breteus_ui::encoding::western;

/// Runs of readable characters, single and double byte, in the order of the file.
pub fn strings(data: &[u8], most: usize) -> Vec<String> {
    const SHORTEST: usize = 5;
    let plain = |b: u8| (32..127).contains(&b) || b == b'\t';
    let mut found: Vec<(usize, String)> = Vec::new();
    let mut start = 0;
    while start < data.len() {
        let n = data[start..].iter().take_while(|b| plain(**b)).count();
        if n >= SHORTEST { found.push((start, String::from_utf8_lossy(&data[start..start + n]).into_owned())); }
        start += n + 1;
    }
    for odd in [0, 1] {
        let mut run = String::new();
        for (i, c) in data.get(odd..).unwrap_or_default().chunks_exact(2).enumerate() {
            if c[1] == 0 && plain(c[0]) { run.push(c[0] as char); continue; }
            if run.len() >= SHORTEST { found.push((odd + 2 * i - 2 * run.len(), std::mem::take(&mut run))); }
            run.clear();
        }
        if run.len() >= SHORTEST { found.push((data.len() - 2 * run.len(), run)); }
    }
    found.sort_by_key(|f| f.0);
    found.into_iter().map(|f| f.1).take(most).collect()
}

pub fn hex(data: &[u8]) -> String {
    data.chunks(16).enumerate().map(|(i, row)| {
        let bytes: String = (0..16).map(|n| row.get(n).map_or("   ".into(), |b| format!("{b:02x} "))).collect();
        format!("{:08x}  {bytes} {}\n", i * 16, row.iter().map(|b| if (32..127).contains(b) { *b as char } else { '·' }).collect::<String>())
    }).collect()
}

/// Remove what a printing terminal would need: `x BACKSPACE x` for bold and colour sequences.
pub fn unformat(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c { '\x08' => { out.pop(); } '\x1b' => { for c in chars.by_ref() { if c.is_ascii_alphabetic() { break; } } } c => out.push(c) }
    }
    out
}

fn escape(c: char, out: &mut String) { match c { '<' => out.push_str("&lt;"), '>' => out.push_str("&gt;"), '&' => out.push_str("&amp;"), c => out.push(c) } }

/// Rich Text as Pango markup: words, paragraphs, bold, italic and underline. Pictures and tables' borders are left out.
pub fn rtf(data: &[u8]) -> String {
    #[derive(Clone, Copy, Default, PartialEq)]
    struct Look { bold: bool, italic: bool, under: bool, hidden: bool, skip: usize }
    let (mut out, mut look, mut stack, mut shown, mut i) = (String::new(), Look { skip: 1, ..Look::default() }, Vec::new(), Look::default(), 0);
    // Characters of an old-style equivalent that follow each Unicode one.
    let mut ignore = 0usize;
    let set = |out: &mut String, shown: &mut Look, look: Look| {
        if (shown.bold, shown.italic, shown.under) == (look.bold, look.italic, look.under) { return; }
        for (on, tag) in [(shown.under, "</u>"), (shown.italic, "</i>"), (shown.bold, "</b>")] { if on { out.push_str(tag); } }
        for (on, tag) in [(look.bold, "<b>"), (look.italic, "<i>"), (look.under, "<u>")] { if on { out.push_str(tag); } }
        *shown = look;
    };
    while i < data.len() {
        let b = data[i];
        i += 1;
        let mut put = |c: char, look: &Look, ignore: &mut usize| { if *ignore > 0 { *ignore -= 1; } else if !look.hidden { set(&mut out, &mut shown, *look); escape(c, &mut out); } };
        match b {
            b'{' => stack.push(look),
            b'}' => { look = stack.pop().unwrap_or(look); ignore = 0; }
            b'\r' | b'\n' => {}
            b'\\' => {
                let Some(&next) = data.get(i) else { break };
                if !next.is_ascii_alphabetic() {
                    i += 1;
                    match next {
                        b'\'' => { let code = data.get(i..i + 2).and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok()); i += 2; if let Some(c) = code { put(western(c), &look, &mut ignore); } }
                        b'*' => look.hidden = true,
                        b'~' => put('\u{a0}', &look, &mut ignore),
                        b'\\' | b'{' | b'}' => put(next as char, &look, &mut ignore),
                        b'\r' | b'\n' => put('\n', &look, &mut ignore),
                        _ => {}
                    }
                    continue;
                }
                let from = i;
                while data.get(i).is_some_and(u8::is_ascii_alphabetic) { i += 1; }
                let word = &data[from..i];
                let from = i;
                if data.get(i) == Some(&b'-') { i += 1; }
                while data.get(i).is_some_and(u8::is_ascii_digit) { i += 1; }
                let number: Option<i32> = std::str::from_utf8(&data[from..i]).ok().and_then(|n| n.parse().ok());
                if data.get(i) == Some(&b' ') { i += 1; }
                match word {
                    b"fonttbl" | b"colortbl" | b"stylesheet" | b"info" | b"pict" | b"header" | b"footer" | b"object" | b"themedata" | b"generator" => look.hidden = true,
                    b"b" => look.bold = number != Some(0), b"i" => look.italic = number != Some(0), b"ul" => look.under = number != Some(0), b"ulnone" => look.under = false,
                    b"plain" => { look.bold = false; look.italic = false; look.under = false; }
                    b"par" | b"line" | b"sect" | b"row" => put('\n', &look, &mut ignore), b"tab" | b"cell" => put('\t', &look, &mut ignore),
                    b"emdash" => put('—', &look, &mut ignore), b"endash" => put('–', &look, &mut ignore), b"bullet" => put('•', &look, &mut ignore),
                    b"lquote" => put('‘', &look, &mut ignore), b"rquote" => put('’', &look, &mut ignore), b"ldblquote" => put('“', &look, &mut ignore), b"rdblquote" => put('”', &look, &mut ignore),
                    b"uc" => look.skip = number.unwrap_or(1).max(0) as usize,
                    b"u" => if let Some(n) = number { put(char::from_u32(if n < 0 { n + 65536 } else { n } as u32).unwrap_or('\u{fffd}'), &look, &mut ignore); ignore = look.skip; },
                    b"bin" => i += number.unwrap_or(0).max(0) as usize,
                    _ => {}
                }
            }
            b => put(western(b), &look, &mut ignore),
        }
    }
    set(&mut out, &mut shown, Look::default());
    out.trim().into()
}

/// Contacts (.vcf) and calendars (.ics) as readable cards.
pub fn cards(text: &str) -> String {
    // Long lines continue on the next one, which then begins with a space.
    let text = text.replace("\r\n", "\n").replace("\n ", "").replace("\n\t", "");
    let mut out = String::new();
    for line in text.lines() {
        let Some((key, value)) = line.split_once(':') else { continue };
        let (name, extra) = key.split_once(';').unwrap_or((key, ""));
        let name = name.rsplit('.').next().unwrap_or(name).to_uppercase();
        let value = value.replace("\\n", ", ").replace("\\,", ",").replace("\\;", ";");
        let kind: Vec<String> = extra.split(';').filter_map(|p| p.strip_prefix("TYPE=").or_else(|| p.strip_prefix("type="))).flat_map(|t| t.split(',')).map(str::to_lowercase).filter(|t| t != "pref" && t != "voice" && t != "internet").collect();
        let mut show = |title: &str, value: &str| { let kind = if kind.is_empty() { String::new() } else { format!(" ({})", kind.join(", ")) }; out.push_str(&format!("  {title}{kind}: {value}\n")); };
        match name.as_str() {
            "BEGIN" if ["VEVENT", "VTODO", "VCARD"].contains(&value.as_str()) => out.push_str(match value.as_str() { "VEVENT" => "\nEvent\n", "VTODO" => "\nTask\n", _ => "\nContact\n" }),
            "X-WR-CALNAME" => out = format!("Calendar: {value}\n{out}"),
            "FN" => show("Name", &value), "SUMMARY" => show("Title", &value), "DTSTART" => show("Starts", &moment(&value)), "DTEND" => show("Ends", &moment(&value)), "DUE" => show("Due", &moment(&value)),
            "LOCATION" => show("Place", &value), "DESCRIPTION" | "NOTE" => show("Note", &value), "ORGANIZER" | "ATTENDEE" => show(if name == "ORGANIZER" { "Organizer" } else { "Guest" }, value.trim_start_matches("mailto:").trim_start_matches("MAILTO:")),
            "RRULE" => show("Repeats", &value.to_lowercase().replace("freq=", "").replace(';', ", ")),
            "TEL" => show("Phone", value.trim_start_matches("tel:")), "EMAIL" => show("Email", &value), "ORG" => show("Organization", value.trim_end_matches(';')), "TITLE" => show("Job", &value), "BDAY" => show("Birthday", &moment(&value)), "URL" => show("Web", &value),
            "ADR" => show("Address", &value.split(';').filter(|p| !p.is_empty()).collect::<Vec<_>>().join(", ")),
            _ => {}
        }
    }
    out.trim().into()
}
fn moment(v: &str) -> String {
    let d = |r: std::ops::Range<usize>| v.get(r).unwrap_or_default();
    if v.len() < 8 || !v.is_ascii() || !d(0..8).bytes().all(|b| b.is_ascii_digit()) { return v.into(); }
    let day = format!("{}-{}-{}", d(0..4), d(4..6), d(6..8));
    if v.len() >= 15 { format!("{day} {}:{}{}", d(9..11), d(11..13), if v.ends_with('Z') { " UTC" } else { "" }) } else { day }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_strings() {
        let mut d = b"\x01\x02hello world\0\x03ab\0\0".to_vec();
        d.extend("wide text".encode_utf16().flat_map(u16::to_le_bytes));
        assert_eq!(strings(&d, 10), ["hello world", "wide text"]);
        assert_eq!(strings(&"to the end".encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>(), 10), ["to the end"]);
        assert!(strings(b"", 5).is_empty() && strings(b"a", 5).is_empty());
        assert!(hex(b"AB\0").starts_with("00000000  41 42 00 "));
    }

    #[test]
    fn rich_text() {
        let t = rtf(br"{\rtf1\ansi{\fonttbl{\f0 Arial;}}{\*\generator Riched20;}\b Bold\b0  & {\i it\'e9}\par \u8364?5 \{x\}\par}");
        assert_eq!(t, "<b>Bold</b> &amp; <i>ité</i>\n€5 {x}");
        rtf(br"{\rtf1 \'"); rtf(b"\\"); rtf(br"\bin99999 x");
    }

    #[test]
    fn contacts_and_events() {
        let v = cards("BEGIN:VCARD\r\nFN:Ann Lee\r\nTEL;TYPE=CELL:+1 555\r\nitem1.EMAIL:a@b.c\r\nADR;TYPE=HOME:;;1 Road;Town;;9;UK\r\nEND:VCARD\r\n");
        assert_eq!(v, "Contact\n  Name: Ann Lee\n  Phone (cell): +1 555\n  Email: a@b.c\n  Address (home): 1 Road, Town, 9, UK");
        assert!(cards("BEGIN:VEVENT\nSUMMARY:Long ti\n tle\\, yes\nDTSTART:20260304T101500Z\nEND:VEVENT").contains("Title: Long title, yes\n  Starts: 2026-03-04 10:15 UTC"));
    }

    #[test]
    fn manual_pages() { assert_eq!(unformat("N\x08NA\x08A \x1b[1mx\x1b[0m"), "NA x"); }
}
