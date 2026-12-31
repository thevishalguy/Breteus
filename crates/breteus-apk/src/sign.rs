//! APK Signature Scheme v2 (https://source.android.com/docs/security/features/apksigning/v2), which every Android since 7 accepts.
//! It says who made a file and that nobody changed it; for a converted bundle that is this computer.
use crate::{Res, read_all, text, write_all};
use sha2::{Digest, Sha256};
use std::{fs, path::Path, process::Command};

const CHUNK: usize = 1 << 20;
/// RSA with PKCS #1 v1.5 padding and SHA-256.
const ALGORITHM: u32 = 0x0103;

fn sized(parts: &[&[u8]]) -> Vec<u8> { let n: usize = parts.iter().map(|p| p.len()).sum(); let mut out = (n as u32).to_le_bytes().to_vec(); for p in parts { out.extend_from_slice(p); } out }
fn u32le(d: &[u8], at: usize) -> Option<usize> { Some(u32::from_le_bytes(d.get(at..at + 4)?.try_into().ok()?) as usize) }

/// Where the list of files begins, and where the record at the very end does.
fn sections(d: &[u8]) -> Option<(usize, usize)> {
    let end = (0..=d.len().checked_sub(22)?).rev().take(65_557).find(|i| d[*i..].starts_with(b"PK\x05\x06"))?;
    let list = u32le(d, end + 16)?;
    (list <= end).then_some((list, end))
}

/// The three parts of the file in pieces of 1 MB, each with its hash, and the hash of those.
fn digest(parts: [&[u8]; 3]) -> Vec<u8> {
    let pieces: Vec<[u8; 32]> = parts.iter().flat_map(|p| p.chunks(CHUNK)).map(|c| Sha256::new().chain_update([0xa5]).chain_update((c.len() as u32).to_le_bytes()).chain_update(c).finalize().into()).collect();
    let mut all = Sha256::new().chain_update([0x5a]).chain_update((pieces.len() as u32).to_le_bytes());
    for p in &pieces { all.update(p); }
    all.finalize().to_vec()
}

fn openssl(args: &[&str]) -> Res<Vec<u8>> {
    let out = Command::new("openssl").args(args).output().map_err(|e| format!("openssl: {e}"))?;
    if out.status.success() { Ok(out.stdout) } else { Err(String::from_utf8_lossy(&out.stderr).trim().to_string()) }
}

pub fn sign(from: &Path, to: &Path, keys: &Path) -> Res<()> {
    fs::create_dir_all(keys).map_err(text)?;
    let (key, certificate) = (keys.join("key.pem"), keys.join("certificate.pem"));
    let (k, c) = (key.to_string_lossy(), certificate.to_string_lossy());
    if !key.exists() || !certificate.exists() {
        openssl(&["req", "-x509", "-newkey", "rsa:2048", "-nodes", "-keyout", &k, "-out", &c, "-subj", "/CN=Breteus", "-days", "10950"])?;
        fs::set_permissions(&key, std::os::unix::fs::PermissionsExt::from_mode(0o600)).map_err(text)?;
    }
    let data = read_all(&mut fs::File::open(from).map_err(text)?)?;
    let (list, end) = sections(&data).ok_or("The app has no list of files.")?;
    let hash = digest([&data[..list], &data[list..end], &data[end..]]);

    let der = openssl(&["x509", "-in", &c, "-outform", "DER"])?;
    let signed = [sized(&[&sized(&[&ALGORITHM.to_le_bytes(), &sized(&[&hash])])]), sized(&[&sized(&[&der])]), sized(&[])].concat();
    let work = to.with_extension("signed-data");
    fs::write(&work, &signed).map_err(text)?;
    let signature = openssl(&["dgst", "-sha256", "-sign", &k, &work.to_string_lossy()]);
    let _ = fs::remove_file(&work);
    let public = openssl(&["pkey", "-in", &k, "-pubout", "-outform", "DER"])?;
    let signer = [sized(&[&signed]), sized(&[&sized(&[&ALGORITHM.to_le_bytes(), &sized(&[&signature?])])]), sized(&[&public])].concat();
    let block = block(&sized(&[&sized(&[&signer])]));

    // The list of files has moved by the length of the block.
    let mut last = data[end..].to_vec();
    last[16..20].copy_from_slice(&((list + block.len()) as u32).to_le_bytes());
    write_all(to, &[&data[..list], &block, &data[list..end], &last])
}

/// The block between the files and their list: its size, one entry with the scheme's number, its size again and a mark.
fn block(value: &[u8]) -> Vec<u8> {
    let entry = [&(value.len() as u64 + 4).to_le_bytes()[..], &0x7109_871a_u32.to_le_bytes(), value].concat();
    let size = (entry.len() as u64 + 24).to_le_bytes();
    [&size[..], &entry, &size, b"APK Sig Block 42"].concat()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_parts_of_a_zip() {
        let mut d = b"files....LIST".to_vec();
        d.extend(b"PK\x05\x06\0\0\0\0\x01\0\x01\0\x04\0\0\0\x09\0\0\0\0\0");
        assert_eq!(sections(&d), Some((9, 13)));
        assert_eq!(sections(b"nothing"), None);
        assert_eq!(sections(b""), None);
    }

    #[test]
    fn block_layout() {
        let b = block(b"abc");
        // 8 + (8 + 4 + 3) + 8 + 16 bytes; both sizes leave out the first one.
        assert_eq!((b.len(), u32le(&b, 0), u32le(&b, 23)), (47, Some(39), Some(39)));
        assert_eq!(u32le(&b, 8), Some(7));
        assert!(b.ends_with(b"APK Sig Block 42"));
        assert_eq!(sized(&[b"ab", b"c"]), b"\x03\0\0\0abc");
    }

    #[test]
    fn hash_of_pieces() {
        let part = |d: &[u8]| -> [u8; 32] { Sha256::digest([&[0xa5][..], &(d.len() as u32).to_le_bytes(), d].concat()).into() };
        let long = vec![7u8; CHUNK + 5];
        let want = Sha256::digest([&[0x5a, 4, 0, 0, 0][..], &part(&long[..CHUNK]), &part(&long[CHUNK..]), &part(b"b"), &part(b"c")].concat());
        assert_eq!(digest([&long, b"b", b"c"]), want.to_vec());
    }
}
