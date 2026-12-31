//! File operations, run off the main thread.
use breteus_ui::{gtk::{gio, prelude::*}, run};
use std::{fs, io, path::{Path, PathBuf}};

#[derive(Clone, Copy, PartialEq)]
pub enum Clash { Replace, KeepBoth }

pub fn clashes(sources: &[PathBuf], target: &Path) -> usize {
    sources.iter().filter(|s| s.file_name().is_some_and(|n| { let d = target.join(n); d.symlink_metadata().is_ok() && d != **s })).count()
}

/// `name.txt`, `name (2).txt`, `name (3).txt`…
pub fn free_name(target: &Path) -> PathBuf {
    if target.symlink_metadata().is_err() { return target.into(); }
    let (stem, ext) = (target.file_stem().unwrap_or_default().to_string_lossy().into_owned(), target.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default());
    (2..).map(|n| target.with_file_name(format!("{stem} ({n}){ext}"))).find(|p| p.symlink_metadata().is_err()).expect("some number is free")
}

pub fn transfer(sources: &[PathBuf], dir: &Path, moving: bool, clash: Clash) -> Result<(), String> {
    for s in sources {
        let show = |e: io::Error| format!("{}: {e}", s.display());
        let name = s.file_name().ok_or("bad file name")?;
        if dir.canonicalize().map_err(show)?.starts_with(s.canonicalize().map_err(show)?) && s.is_dir() { return Err(format!("{} cannot be placed inside itself", s.display())); }
        let mut to = dir.join(name);
        if to == *s { if moving { continue; } to = free_name(&to); }
        else if to.symlink_metadata().is_ok() {
            // Never destroy what is replaced: it goes to the trash.
            if clash == Clash::Replace { gio::File::for_path(&to).trash(gio::Cancellable::NONE).map_err(|e| e.message().to_string())?; } else { to = free_name(&to); }
        }
        if moving && fs::rename(s, &to).is_ok() { continue; }
        if let Err(e) = copy_tree(s, &to) { let _ = remove(&to); return Err(show(e)); }
        // The original goes only after its copy is complete.
        if moving { remove(s).map_err(show)?; }
    }
    Ok(())
}

fn copy_tree(from: &Path, to: &Path) -> io::Result<()> {
    let meta = from.symlink_metadata()?;
    if meta.is_symlink() { return std::os::unix::fs::symlink(fs::read_link(from)?, to); }
    if !meta.is_dir() {
        if !meta.is_file() { return Err(io::Error::other("special files cannot be copied")); }
        fs::copy(from, to)?;
        let f = fs::File::options().write(true).open(to);
        // Read-only files refuse this; the date is not worth failing over.
        if let (Ok(f), Ok(t)) = (f, meta.modified()) { let _ = f.set_modified(t); }
        return Ok(());
    }
    fs::create_dir(to)?;
    for e in fs::read_dir(from)? { let e = e?; copy_tree(&e.path(), &to.join(e.file_name()))?; }
    fs::set_permissions(to, meta.permissions())
}
fn remove(p: &Path) -> io::Result<()> { if p.symlink_metadata()?.is_dir() { fs::remove_dir_all(p) } else { fs::remove_file(p) } }

pub fn delete(uris: &[String]) -> Result<(), String> {
    for u in uris {
        let f = gio::File::for_uri(u);
        // Items directly inside the trash delete whole, folders included.
        match f.path().filter(|_| !f.has_uri_scheme("trash")) { Some(p) => remove(&p).map_err(|e| format!("{}: {e}", p.display()))?, None => f.delete(gio::Cancellable::NONE).map_err(|e| e.message().to_string())? }
    }
    Ok(())
}

pub fn restore(items: &[(String, String)]) -> Result<(), String> {
    for (uri, origin) in items {
        let to = free_name(Path::new(origin));
        if let Some(d) = to.parent() { fs::create_dir_all(d).map_err(|e| e.to_string())?; }
        gio::File::for_uri(uri).move_(&gio::File::for_path(to), gio::FileCopyFlags::NOFOLLOW_SYMLINKS, gio::Cancellable::NONE, None).map_err(|e| e.message().to_string())?;
    }
    Ok(())
}

pub fn is_archive(p: &Path) -> bool {
    let n = p.to_string_lossy().to_lowercase();
    [".zip", ".7z", ".rar", ".tar", ".tar.gz", ".tgz", ".tar.xz", ".txz", ".tar.zst", ".tar.bz2", ".tbz2"].iter().any(|e| n.ends_with(e))
}
/// Unpack into a new folder so an archive can never overwrite existing files. Returns the folder with the contents.
pub fn extract(p: &Path, dir: &Path) -> Result<PathBuf, String> {
    let name = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let stem = name.split_once(".tar").map(|s| s.0).unwrap_or_else(|| name.rsplit_once('.').map_or(&name, |s| s.0));
    let out = free_name(&dir.join(stem));
    fs::create_dir(&out).map_err(|e| e.to_string())?;
    let (src, dst) = (p.to_string_lossy(), out.to_string_lossy());
    // bsdtar reads every format above and refuses paths that lead out of the folder.
    if let Err(e) = run(&["bsdtar", "--no-same-owner", "-xf", &src, "-C", &dst]) { let _ = fs::remove_dir_all(&out); return Err(e); }
    // Most archives hold one folder; show what is in it.
    let mut inside = fs::read_dir(&out).map_err(|e| e.to_string())?.flatten();
    Ok(match (inside.next(), inside.next()) { (Some(one), None) if one.path().is_dir() => one.path(), _ => out })
}
pub fn compress(sources: &[PathBuf], dir: &Path) -> Result<(), String> {
    let first = sources.first().ok_or("nothing selected")?;
    let out = free_name(&dir.join(format!("{}.zip", if sources.len() == 1 { first.file_stem().unwrap_or_default().to_string_lossy() } else { "Archive".into() })));
    let names: Vec<String> = sources.iter().filter_map(|s| Some(format!("./{}", s.strip_prefix(dir).ok()?.to_string_lossy()))).collect();
    let status = std::process::Command::new("zip").args(["-q", "-r", "-y"]).arg(&out).args(&names).current_dir(dir).output().map_err(|e| e.to_string())?;
    if status.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&status.stdout).trim().to_string()) }
}

pub fn size(p: &Path) -> (u64, u64) {
    let (mut total, mut count, mut queue) = (0, 0, vec![p.to_path_buf()]);
    while let Some(d) = queue.pop() {
        for e in fs::read_dir(d).into_iter().flatten().flatten() {
            let Ok(m) = e.metadata() else { continue };
            if m.is_dir() { queue.push(e.path()) } else { total += m.len(); count += 1; }
        }
    }
    (total, count)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copy_move_and_name_clashes() {
        let d = std::env::temp_dir().join(format!("breteus-ops-{}", std::process::id()));
        let (a, b) = (d.join("a"), d.join("b"));
        fs::create_dir_all(a.join("sub")).unwrap();
        fs::create_dir_all(&b).unwrap();
        fs::write(a.join("sub/x.txt"), "one").unwrap();
        fs::write(a.join("x.txt"), "two").unwrap();
        fs::write(b.join("x.txt"), "kept").unwrap();
        transfer(&[a.join("x.txt"), a.join("sub")], &b, false, Clash::KeepBoth).unwrap();
        assert_eq!(fs::read_to_string(b.join("x.txt")).unwrap(), "kept");
        assert_eq!(fs::read_to_string(b.join("x (2).txt")).unwrap(), "two");
        assert_eq!(fs::read_to_string(b.join("sub/x.txt")).unwrap(), "one");
        assert!(transfer(std::slice::from_ref(&a), &a.join("sub"), true, Clash::KeepBoth).is_err());
        transfer(&[a.join("x.txt")], &a.join("sub"), true, Clash::KeepBoth).unwrap();
        assert!(!a.join("x.txt").exists() && a.join("sub/x (2).txt").exists());
        assert_eq!(size(&a), (6, 2));
        fs::remove_dir_all(d).unwrap();
    }
}
