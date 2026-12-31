//! A second pseudo-terminal that carries only the error output of commands, so that it can be shown in red.
//! `/usr/share/breteus/terminal.sh` points each command's stderr at it.
use breteus_ui::gtk::{glib, prelude::*};
use std::{ffi::CStr, fs::File, io::{self, Read, Write}, os::fd::{AsRawFd, FromRawFd}};
use vte::prelude::*;

/// Sent by the shell before each prompt; the answer tells it that everything so far is on the screen.
const SYNC: u8 = 1;
/// Sent before a command that also reports normal progress on stderr, such as git.
const CHATTY: u8 = 2;

/// Returns the device path for the shell. Reading stops when the terminal is destroyed.
pub fn attach(t: &vte::Terminal) -> io::Result<String> {
    let (master, slave, path) = open()?;
    let size = master.try_clone()?;
    // Commands may ask stderr for the window size. Enter is the last moment before one starts.
    t.connect_commit(move |t, _, _| set_size(&size, t));
    let mut master = master;
    let mut chatty = false;
    // Below the priority VTE reads with: output that came before an error is shown before it.
    let source = glib_unix::unix_fd_add_local_full(master.as_raw_fd(), glib::Priority::LOW, glib::IOCondition::IN, glib::clone!(#[weak] t, #[upgrade_or] glib::ControlFlow::Break, move |_, _| {
        let _keep = &slave; // without an open slave the master reports an error between commands
        let mut buffer = [0u8; 16384];
        let n = match master.read(&mut buffer) { Ok(n) => n, Err(e) if e.kind() == io::ErrorKind::WouldBlock => 0, Err(_) => return glib::ControlFlow::Break };
        let mut data = buffer[..n].to_vec();
        let sync = data.contains(&SYNC);
        chatty |= data.contains(&CHATTY);
        data.retain(|b| ![SYNC, CHATTY].contains(b));
        if !data.is_empty() { t.feed(&if chatty { by_line(&data) } else { red(&data) }); }
        if sync { chatty = false; let _ = master.write_all(b"\n"); }
        glib::ControlFlow::Continue
    }));
    t.connect_destroy(move |_| if let Some(s) = glib::MainContext::default().find_source_by_id(&source) { s.destroy(); });
    Ok(path)
}

fn open() -> io::Result<(File, File, String)> {
    let check = |rc: i32| if rc < 0 { Err(io::Error::last_os_error()) } else { Ok(rc) };
    // SAFETY: plain system calls; each descriptor is checked and then owned by exactly one File, and the buffers outlive the calls.
    unsafe {
        let master = File::from_raw_fd(check(libc::posix_openpt(libc::O_RDWR | libc::O_NOCTTY | libc::O_CLOEXEC | libc::O_NONBLOCK))?);
        check(libc::grantpt(master.as_raw_fd()))?;
        check(libc::unlockpt(master.as_raw_fd()))?;
        let mut name = [0 as libc::c_char; 64];
        if libc::ptsname_r(master.as_raw_fd(), name.as_mut_ptr(), name.len()) != 0 { return Err(io::Error::last_os_error()); }
        let slave = File::from_raw_fd(check(libc::open(name.as_ptr(), libc::O_RDWR | libc::O_NOCTTY | libc::O_CLOEXEC))?);
        // The answers to SYNC are for the shell only, not for the screen.
        let mut mode: libc::termios = std::mem::zeroed();
        check(libc::tcgetattr(slave.as_raw_fd(), &mut mode))?;
        mode.c_lflag &= !libc::ECHO;
        check(libc::tcsetattr(slave.as_raw_fd(), libc::TCSANOW, &mode))?;
        Ok((master, slave, CStr::from_ptr(name.as_ptr()).to_string_lossy().into_owned()))
    }
}

fn set_size(master: &File, t: &vte::Terminal) {
    let size = libc::winsize { ws_row: t.row_count() as u16, ws_col: t.column_count() as u16, ws_xpixel: 0, ws_ypixel: 0 };
    // SAFETY: the descriptor is open and the kernel only reads the structure.
    unsafe { libc::ioctl(master.as_raw_fd(), libc::TIOCSWINSZ, &size); }
}

/// Red only for the lines that sound like an error.
fn by_line(data: &[u8]) -> Vec<u8> {
    const SIGNS: [&str; 14] = ["error", "fatal", "fail", "cannot", "could not", "couldn't", "unable", "denied", "not found", "no such", "refused", "invalid", "unknown", "unexpected"];
    data.split_inclusive(|b| *b == b'\n').flat_map(|line| {
        let text = String::from_utf8_lossy(line).to_lowercase();
        if SIGNS.iter().any(|s| text.contains(s)) { red(line) } else { line.to_vec() }
    }).collect()
}

/// Red until the end of the data. Colours that a program chose itself stay; when it resets them, red comes back.
fn red(data: &[u8]) -> Vec<u8> {
    const RED: &[u8] = b"\x1b[31m";
    // Progress bars also go to stderr. They return to the start of the line, which error messages never do.
    let progress = data.iter().enumerate().any(|(i, b)| *b == b'\r' && data.get(i + 1).is_some_and(|n| *n != b'\n' && *n != b'\r'));
    if progress { return data.to_vec(); }
    let mut out = RED.to_vec();
    let mut rest = data;
    while !rest.is_empty() {
        let reset = [&b"\x1b[0m"[..], b"\x1b[m"].into_iter().find(|r| rest.starts_with(r));
        match reset {
            Some(r) => { out.extend(r); out.extend(RED); rest = &rest[r.len()..]; }
            None => { out.push(rest[0]); rest = &rest[1..]; }
        }
    }
    out.extend(b"\x1b[39m");
    out
}

#[cfg(test)]
mod tests {
    use super::{by_line, red};

    #[test]
    fn colours_errors_only() {
        assert_eq!(red(b"no such file\r\n"), b"\x1b[31mno such file\r\n\x1b[39m");
        assert_eq!(red(b"\x1b[1mE\x1b[0m: x"), b"\x1b[31m\x1b[1mE\x1b[0m\x1b[31m: x\x1b[39m");
        assert_eq!(red(b" 10%\r 20%"), b" 10%\r 20%");
    }

    #[test]
    fn chatty_commands() {
        assert_eq!(by_line(b"Cloning into 'x'...\r\nfatal: no repository\r\n"), b"Cloning into 'x'...\r\n\x1b[31mfatal: no repository\r\n\x1b[39m");
    }

    #[test]
    fn second_terminal_carries_data() {
        use std::io::{Read, Write};
        let (mut master, mut slave, path) = super::open().unwrap();
        assert!(path.starts_with("/dev/pts/"));
        slave.write_all(b"oops\n").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(50));
        let mut b = [0; 16];
        let n = master.read(&mut b).unwrap();
        assert_eq!(&b[..n], b"oops\r\n");
    }
}
