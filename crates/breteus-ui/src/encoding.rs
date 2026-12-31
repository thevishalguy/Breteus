//! Text as Windows, Macs and Linux write it, and back again without changing its kind.

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Encoding { #[default] Utf8, Utf8Mark, Wide, WideMark, WideBig, Western }

impl Encoding {
    pub const ALL: [(Self, &str); 6] = [(Self::Utf8, "UTF-8"), (Self::Utf8Mark, "UTF-8 with BOM"), (Self::Wide, "UTF-16 LE without BOM"), (Self::WideMark, "UTF-16 LE"), (Self::WideBig, "UTF-16 BE"), (Self::Western, "Windows-1252")];
    pub fn name(self) -> &'static str { Self::ALL.iter().find(|e| e.0 == self).expect("lists them all").1 }
    pub fn from_name(name: &str) -> Self { Self::ALL.iter().find(|e| e.1 == name).map_or(Self::Utf8, |e| e.0) }

    /// `None` if this encoding has no code for one of the characters.
    pub fn encode(self, text: &str) -> Option<Vec<u8>> {
        let wide = |mark: &[u8], big: bool| mark.iter().copied().chain(text.encode_utf16().flat_map(|u| if big { u.to_be_bytes() } else { u.to_le_bytes() })).collect();
        Some(match self {
            Self::Utf8 => text.into(),
            Self::Utf8Mark => [b"\xef\xbb\xbf", text.as_bytes()].concat(),
            Self::Wide => wide(b"", false), Self::WideMark => wide(b"\xff\xfe", false), Self::WideBig => wide(b"\xfe\xff", true),
            Self::Western => return text.chars().map(|c| if c.is_ascii() { Some(c as u8) } else { (0x80..=0xff).find(|b| western(*b) == c) }).collect(),
        })
    }
}

/// `None` for anything that is not text.
pub fn decode(data: &[u8]) -> Option<(String, Encoding)> {
    let wide = |d: &[u8], big: bool| { if !d.len().is_multiple_of(2) { return None; } let u: Vec<u16> = d.chunks_exact(2).map(|c| if big { u16::from_be_bytes([c[0], c[1]]) } else { u16::from_le_bytes([c[0], c[1]]) }).collect(); String::from_utf16(&u).ok().filter(|t| !t.contains('\0')) };
    if let Some(d) = data.strip_prefix(b"\xff\xfe") { return Some((wide(d, false)?, Encoding::WideMark)); }
    if let Some(d) = data.strip_prefix(b"\xfe\xff") { return Some((wide(d, true)?, Encoding::WideBig)); }
    if let Some(d) = data.strip_prefix(b"\xef\xbb\xbf") { return Some((String::from_utf8(d.into()).ok().filter(|t| !t.contains('\0'))?, Encoding::Utf8Mark)); }
    // Tab, line ends, form feed, escape and backspace occur in text; other control characters do not.
    let control = |b: &u8| *b < 32 && !b"\t\n\r\x0c\x1b\x08".contains(b);
    if !data.iter().any(control) {
        return Some(match std::str::from_utf8(data) { Ok(t) => (t.into(), Encoding::Utf8), Err(_) => (data.iter().map(|b| western(*b)).collect(), Encoding::Western) });
    }
    // Windows also writes UTF-16 without a mark: nearly every second byte of Latin text is then zero.
    let pairs = data.chunks_exact(2);
    if data.len() >= 8 && pairs.clone().filter(|c| c[1] == 0).count() * 10 > pairs.len() * 8 && !pairs.clone().any(|c| c[1] == 0 && control(&c[0])) { return Some((wide(data, false)?, Encoding::Wide)); }
    None
}

/// Windows-1252, the usual 8-bit encoding of Western Windows.
pub fn western(b: u8) -> char {
    const HIGH: [char; 32] = ['€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ'];
    if (0x80..0xa0).contains(&b) { HIGH[b as usize - 0x80] } else { b as char }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_changes_on_the_way_back() {
        for (e, _) in Encoding::ALL {
            let data = e.encode("[Version]\r\nName=\"Café\"\r\n").unwrap();
            let (text, found) = decode(&data).unwrap();
            assert_eq!((text.as_str(), found), ("[Version]\r\nName=\"Café\"\r\n", e));
            assert_eq!(found.encode(&text).unwrap(), data);
            assert_eq!(Encoding::from_name(e.name()), e);
        }
        // Every single byte survives, also those Windows-1252 does not define.
        let all: Vec<u8> = (32..=255).collect();
        assert_eq!(Encoding::Western.encode(&decode(&all).unwrap().0).unwrap(), all);
        assert!(Encoding::Western.encode("漢").is_none());
    }

    #[test]
    fn refuses_binary() {
        for d in [&b"\x7fELF\x02\x01\x01\0\0\0"[..], b"a\0b", b"\xff\xfe\x41", b"MZ\x90\0\x03\0\0\0\x04\0\0\0"] { assert!(decode(d).is_none()); }
        assert_eq!(decode(b"").unwrap().0, "");
    }
}
