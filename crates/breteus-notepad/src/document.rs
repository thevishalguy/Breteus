//! Reading and writing text without changing its line endings or encoding, and crash backups.
use breteus_ui::encoding::{Encoding, decode};
use std::{fs, path::{Path, PathBuf}};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ending { Lf, Crlf }
impl Ending { pub fn name(self) -> &'static str { match self { Self::Lf => "LF", Self::Crlf => "CRLF" } } }
pub struct Document { pub text: String, pub ending: Ending, pub encoding: Encoding }

const LIMIT: u64 = 64 << 20;

pub fn read(path: &Path) -> Result<Document, String> {
    let meta = fs::metadata(path).map_err(|e| e.to_string())?;
    if !meta.is_file() { return Err("This is not a regular file".into()); }
    if meta.len() > LIMIT { return Err("Files over 64 MB cannot be edited here".into()); }
    parse(fs::read(path).map_err(|e| e.to_string())?)
}

fn parse(data: Vec<u8>) -> Result<Document, String> {
    // Saving a lossy conversion would corrupt the file, so refuse instead.
    let (text, encoding) = decode(&data).ok_or("This file is not text. Open it with the File Viewer to see what is in it.")?;
    let crlf = text.matches("\r\n").count();
    let ending = if crlf > 0 && crlf * 2 >= text.matches('\n').count() { Ending::Crlf } else { Ending::Lf };
    Ok(Document { text: text.replace("\r\n", "\n"), ending, encoding })
}

fn encode(text: &str, ending: Ending) -> String { if ending == Ending::Crlf { text.replace('\n', "\r\n") } else { text.into() } }

pub fn write(path: &Path, text: &str, ending: Ending, encoding: Encoding) -> std::io::Result<()> {
    let data = encoding.encode(&encode(text, ending)).ok_or_else(|| std::io::Error::other(format!("it has characters that {} cannot hold. Choose “Save as UTF-8” in the menu.", encoding.name())))?;
    // Follow links so the target is replaced, not the link.
    let real = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    breteus_config::write_atomic(&real, &data)
}

pub fn backup(file: &Path, path: Option<&Path>, text: &str, ending: Ending, encoding: Encoding) -> std::io::Result<()> {
    let data = serde_json::json!({ "path": path, "text": text, "crlf": ending == Ending::Crlf, "encoding": encoding.name() }).to_string();
    if fs::read(file).is_ok_and(|old| old == data.as_bytes()) { return Ok(()); }
    breteus_config::write_atomic(file, data.as_bytes())
}
pub fn restore(file: &Path) -> Option<(Option<PathBuf>, String, Ending, Encoding)> {
    let v: serde_json::Value = serde_json::from_slice(&fs::read(file).ok()?).ok()?;
    Some((v["path"].as_str().map(PathBuf::from), v["text"].as_str()?.into(), if v["crlf"].as_bool()? { Ending::Crlf } else { Ending::Lf }, Encoding::from_name(v["encoding"].as_str().unwrap_or_default())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_endings_survive_a_round_trip() {
        for original in ["a\r\nb\r\n", "a\nb\n", "", "no newline"] {
            let d = parse(original.into()).unwrap();
            assert!(!d.text.contains('\r'));
            assert_eq!(encode(&d.text, d.ending), original);
        }
        assert!(parse(vec![0xff, 0xfe, 0x41]).is_err());
        assert!(parse(b"a\0b".to_vec()).is_err());
    }

    #[test]
    fn backups_restore() {
        let f = std::env::temp_dir().join(format!("breteus-note-{}.json", std::process::id()));
        backup(&f, Some(Path::new("/x/y.txt")), "héllo\n", Ending::Crlf, Encoding::WideMark).unwrap();
        assert_eq!(restore(&f), Some((Some(PathBuf::from("/x/y.txt")), "héllo\n".into(), Ending::Crlf, Encoding::WideMark)));
        fs::remove_file(f).unwrap();
    }
}
