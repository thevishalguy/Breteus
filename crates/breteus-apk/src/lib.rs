//! Android packages: what is in an .apk or .aab, and turning a bundle (.aab), which is made for shops, into an app that installs.
mod sign;

use std::{fs, io::{self, Read, Seek, Write}, path::Path, process::Command};
use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};

type Res<T> = Result<T, String>;
fn text(e: impl std::fmt::Display) -> String { e.to_string() }

#[derive(Clone, Debug, Default, PartialEq)]
pub struct About {
    pub label: String, pub package: String, pub version: String,
    /// Android API levels.
    pub least: u32, pub target: u32,
    /// Processors with own program code in it; empty if it runs on all.
    pub processors: Vec<String>,
    pub permissions: Vec<String>,
}

impl About {
    /// The Android here has the computer's processor.
    pub fn runs_here(&self) -> bool { self.processors.is_empty() || self.processors.iter().any(|p| p == "x86_64" || p == "x86") }
    pub fn android(&self) -> String { release(self.least) }
}

/// "Android 5" for level 21.
pub fn release(level: u32) -> String {
    match level { 0 => "any Android".into(), 1..=20 => "Android 4 or older".into(), 21 | 22 => "Android 5".into(), 23 => "Android 6".into(), 24 | 25 => "Android 7".into(), 26 | 27 => "Android 8".into(), 28..=30 => format!("Android {}", level - 19), 31 | 32 => "Android 12".into(), n => format!("Android {}", n - 20) }
}

fn tool(argv: &[&str]) -> Res<String> {
    let out = Command::new("timeout").arg("120").args(argv).env("LC_ALL", "C.UTF-8").output().map_err(|e| format!("{}: {e}", argv[0]))?;
    let words = String::from_utf8_lossy(&out.stdout).into_owned();
    // aapt2 complains about small things and still answers.
    if out.status.success() || words.contains("package: name=") { return Ok(words); }
    Err(String::from_utf8_lossy(&out.stderr).lines().last().unwrap_or("The package cannot be read").trim().to_string())
}

/// `work` is an empty folder for files on the way.
pub fn about(path: &Path, work: &Path) -> Res<About> {
    let bundle = is_bundle(path);
    let plain = work.join("proto.apk");
    if bundle { unwrap(path, &plain)?; }
    let answer = tool(&["aapt2", "dump", "badging", &if bundle { &plain } else { path }.to_string_lossy()]);
    if bundle { let _ = fs::remove_file(plain); }
    let a = badging(&answer?);
    if a.package.is_empty() { Err("This is not an Android app, or it is damaged.".into()) } else { Ok(a) }
}

/// Bundles keep the main part of the app in a folder of its own.
pub fn is_bundle(path: &Path) -> bool { fs::File::open(path).ok().and_then(|f| ZipArchive::new(f).ok()).is_some_and(|z| z.index_for_name("base/manifest/AndroidManifest.xml").is_some()) }

fn badging(answer: &str) -> About {
    let mut a = About::default();
    let quoted = |l: &str, key: &str| l.split_once(&format!("{key}='")).and_then(|r| r.1.split('\'').next()).unwrap_or_default().to_string();
    for l in answer.lines() {
        let (key, rest) = l.split_once(':').unwrap_or((l, ""));
        match key {
            "package" => { a.package = quoted(rest, "name"); a.version = quoted(rest, "versionName"); }
            "sdkVersion" | "minSdkVersion" => a.least = rest.trim_matches('\'').parse().unwrap_or(0),
            "targetSdkVersion" => a.target = rest.trim_matches('\'').parse().unwrap_or(0),
            "application-label" => a.label = rest.trim_matches('\'').into(),
            "application" if a.label.is_empty() => a.label = quoted(rest, "label"),
            "uses-permission" => { let p = quoted(rest, "name"); if !p.is_empty() { a.permissions.push(p.trim_start_matches("android.permission.").into()); } }
            "native-code" | "alt-native-code" => a.processors.extend(rest.split('\'').filter(|p| !p.trim().is_empty()).map(String::from)),
            _ => {}
        }
    }
    if a.label.is_empty() { a.label = a.package.clone(); }
    a.permissions.sort();
    a.permissions.dedup();
    a
}

/// Where a file of a bundle belongs in an app.
fn place(name: &str) -> Option<String> {
    let inner = name.strip_prefix("base/")?;
    if inner == "manifest/AndroidManifest.xml" { return Some("AndroidManifest.xml".into()); }
    if inner == "resources.pb" { return Some(inner.into()); }
    for (folder, keep) in [("dex/", false), ("root/", false), ("res/", true), ("assets/", true), ("lib/", true)] {
        if let Some(rest) = inner.strip_prefix(folder) { return (!rest.is_empty() && !rest.ends_with('/')).then(|| if keep { inner.into() } else { rest.into() }); }
    }
    None
}

/// The main part of a bundle as an app whose tables are still in the bundle's form.
fn unwrap(bundle: &Path, out: &Path) -> Res<()> {
    let mut from = ZipArchive::new(fs::File::open(bundle).map_err(text)?).map_err(text)?;
    let mut to = ZipWriter::new(fs::File::create(out).map_err(text)?);
    for i in 0..from.len() {
        let f = from.by_index_raw(i).map_err(text)?;
        if let Some(name) = place(f.name()) { to.raw_copy_file_rename(f, name).map_err(text)?; }
    }
    to.finish().map_err(text)?;
    Ok(())
}

/// Program code and the resource table go in without compression, as today's Android reads them in place.
/// Files that are not compressed start at multiples that Android can map into memory: program code at whole pages, all others at four bytes.
fn align(from: &Path, to: &Path) -> Res<()> {
    let mut from = ZipArchive::new(fs::File::open(from).map_err(text)?).map_err(text)?;
    let mut to = ZipWriter::new(fs::File::create(to).map_err(text)?);
    for i in 0..from.len() {
        let f = from.by_index_raw(i).map_err(text)?;
        let in_place = f.name().ends_with(".so") || f.name() == "resources.arsc";
        if f.compression() != CompressionMethod::Stored && !in_place { to.raw_copy_file(f).map_err(text)?; continue; }
        drop(f);
        let mut f = from.by_index(i).map_err(text)?;
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored).with_alignment(if f.name().ends_with(".so") { 16384 } else { 4 });
        to.start_file(f.name().to_string(), options).map_err(text)?;
        io::copy(&mut f, &mut to).map_err(text)?;
    }
    to.finish().map_err(text)?;
    Ok(())
}

/// Make an installable app from a bundle. `keys` keeps the key that signs it, so that a newer version can replace this one.
pub fn from_bundle(bundle: &Path, out: &Path, work: &Path, keys: &Path) -> Res<()> {
    let (proto, binary, aligned) = (work.join("proto.apk"), work.join("binary.apk"), work.join("aligned.apk"));
    unwrap(bundle, &proto)?;
    tool(&["aapt2", "convert", "--output-format", "binary", "-o", &binary.to_string_lossy(), &proto.to_string_lossy()])?;
    align(&binary, &aligned)?;
    sign::sign(&aligned, out, keys)
}

/// Read a whole file of an archive in memory.
fn read_all(f: &mut (impl Read + Seek)) -> Res<Vec<u8>> { let mut d = Vec::new(); f.read_to_end(&mut d).map_err(text)?; Ok(d) }
fn write_all(path: &Path, parts: &[&[u8]]) -> Res<()> { let mut f = fs::File::create(path).map_err(text)?; for p in parts { f.write_all(p).map_err(text)?; } Ok(()) }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_aapt_says() {
        let a = badging("package: name='org.example.app' versionCode='7' versionName='1.2' compileSdkVersion='34'\nminSdkVersion:'21'\ntargetSdkVersion:'33'\nuses-permission: name='android.permission.INTERNET'\nuses-permission: name='android.permission.CAMERA'\napplication-label:'Ex'\napplication-label-de:'Bsp'\napplication: label='Other' icon='x.png'\nnative-code: 'arm64-v8a' 'x86_64'\n");
        assert_eq!((a.label.as_str(), a.package.as_str(), a.version.as_str(), a.least, a.target), ("Ex", "org.example.app", "1.2", 21, 33));
        assert_eq!((a.permissions.clone(), a.runs_here()), (vec!["CAMERA".to_string(), "INTERNET".into()], true));
        assert!(!badging("native-code: 'arm64-v8a' 'armeabi-v7a'").runs_here());
        assert!(badging("package: name='x'").runs_here());
        assert_eq!([21, 28, 30, 31, 33, 35].map(release), ["Android 5", "Android 9", "Android 11", "Android 12", "Android 13", "Android 15"]);
    }

    #[test]
    fn bundle_places() {
        for (from, to) in [("base/manifest/AndroidManifest.xml", Some("AndroidManifest.xml")), ("base/dex/classes2.dex", Some("classes2.dex")), ("base/res/a/b.xml", Some("res/a/b.xml")), ("base/lib/x86_64/l.so", Some("lib/x86_64/l.so")), ("base/root/META-INF/x", Some("META-INF/x")), ("base/native.pb", None), ("BundleConfig.pb", None), ("base/dex/", None), ("extra/dex/classes.dex", None)] { assert_eq!(place(from).as_deref(), to, "{from}"); }
    }

    #[test]
    fn alignment() {
        let dir = std::env::temp_dir().join(format!("breteus-apk-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let (a, b) = (dir.join("a.zip"), dir.join("b.zip"));
        let mut z = ZipWriter::new(fs::File::create(&a).unwrap());
        for (n, m) in [("one.txt", CompressionMethod::Deflated), ("lib/x86_64/l.so", CompressionMethod::Deflated), ("resources.arsc", CompressionMethod::Stored)] { z.start_file(n, SimpleFileOptions::default().compression_method(m)).unwrap(); z.write_all(b"some content").unwrap(); }
        z.finish().unwrap();
        align(&a, &b).unwrap();
        let mut z = ZipArchive::new(fs::File::open(&b).unwrap()).unwrap();
        for (n, step) in [("lib/x86_64/l.so", 16384), ("resources.arsc", 4), ("one.txt", 1)] {
            let mut f = z.by_name(n).unwrap();
            assert_eq!(f.data_start().unwrap_or_default() % step, 0, "{n}");
            assert_eq!(f.compression() == CompressionMethod::Stored, step > 1, "{n}");
            let mut t = String::new();
            f.read_to_string(&mut t).unwrap();
            assert_eq!(t, "some content");
        }
        fs::remove_dir_all(dir).unwrap();
    }
}
