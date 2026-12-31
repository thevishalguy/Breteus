//! Pictures of a screen, straight from the compositor.
use std::{os::fd::{AsFd, AsRawFd, FromRawFd, OwnedFd}, time::{Duration, Instant}};
use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum, globals::{GlobalListContents, registry_queue_init},
    protocol::{wl_buffer::WlBuffer, wl_output::{self, WlOutput}, wl_registry::WlRegistry, wl_shm::{Format, WlShm}, wl_shm_pool::WlShmPool}};
use wayland_protocols_wlr::screencopy::v1::client::{zwlr_screencopy_frame_v1::{self as frame, ZwlrScreencopyFrameV1}, zwlr_screencopy_manager_v1::ZwlrScreencopyManagerV1};

/// One picture as it lies in shared memory.
pub struct Picture<'a> { data: &'a [u8], pub width: usize, pub height: usize, stride: usize, pub format: Format, flipped: bool }

impl Picture<'_> {
    /// Bytes of a pixel.
    fn depth(&self) -> usize { if matches!(self.format, Format::Bgr888 | Format::Rgb888) { 3 } else { 4 } }
    /// The top left part, row after row from the top, without gaps.
    pub fn packed(&self, width: usize, height: usize) -> Vec<u8> {
        let mut out = Vec::with_capacity(width * height * self.depth());
        for y in 0..height {
            let from = if self.flipped { self.height - 1 - y } else { y } * self.stride;
            out.extend_from_slice(&self.data[from..from + width * self.depth()]);
        }
        out
    }
}

struct Memory { at: *mut libc::c_void, size: usize, shape: (Format, u32, u32, u32), buffer: WlBuffer }
impl Drop for Memory {
    // SAFETY: mapped with this size in `Screen::memory`, and no picture outlives the borrow of the screen.
    fn drop(&mut self) { self.buffer.destroy(); unsafe { libc::munmap(self.at, self.size); } }
}

#[derive(Default)]
struct State { outputs: Vec<(WlOutput, String)>, offer: Option<(Format, u32, u32, u32)>, offered: bool, flipped: bool,
    /// Whether the last request succeeded, once that is known.
    done: Option<bool> }

pub struct Screen { queue: EventQueue<State>, state: State, conn: Connection, manager: ZwlrScreencopyManagerV1, shm: WlShm, output: WlOutput, memory: Option<Memory>,
    /// A request the compositor has not answered yet.
    waiting: Option<ZwlrScreencopyFrameV1> }

impl Screen {
    /// `name` is the connector, such as `HDMI-A-1`.
    pub fn open(name: &str) -> Result<Self, String> {
        let text = |e: &dyn std::fmt::Display| format!("The screen cannot be read: {e}");
        let conn = Connection::connect_to_env().map_err(|e| text(&e))?;
        let (globals, mut queue) = registry_queue_init::<State>(&conn).map_err(|e| text(&e))?;
        let qh = queue.handle();
        let manager = globals.bind(&qh, 3..=3, ()).map_err(|e| text(&e))?;
        let shm = globals.bind(&qh, 1..=1, ()).map_err(|e| text(&e))?;
        let mut state = State::default();
        for g in globals.contents().clone_list().iter().filter(|g| g.interface == WlOutput::interface().name) {
            state.outputs.push((globals.registry().bind(g.name, g.version.min(4), &qh, ()), String::new()));
        }
        queue.roundtrip(&mut state).map_err(|e| text(&e))?;
        let output = state.outputs.iter().find(|o| o.1 == name).map(|o| o.0.clone()).ok_or(format!("The screen {name} is not there."))?;
        Ok(Self { queue, state, conn, manager, shm, output, memory: None, waiting: None })
    }

    /// Handle events until `ready` or the end.
    fn wait(&mut self, end: Instant, ready: fn(&State) -> bool) -> Result<bool, String> {
        let gone = |_: wayland_client::backend::WaylandError| "The connection to the desktop was lost.".to_string();
        loop {
            self.queue.dispatch_pending(&mut self.state).map_err(|e| e.to_string())?;
            if ready(&self.state) { return Ok(true); }
            self.conn.flush().map_err(|e| e.to_string())?;
            let Some(read) = self.queue.prepare_read() else { continue };
            let left = end.saturating_duration_since(Instant::now());
            let mut fd = libc::pollfd { fd: read.connection_fd().as_raw_fd(), events: libc::POLLIN, revents: 0 };
            // SAFETY: one valid pollfd.
            if unsafe { libc::poll(&mut fd, 1, left.as_millis() as i32 + 1) } > 0 { read.read().map(drop).map_err(gone)?; }
            else if Instant::now() >= end { return Ok(false); }
        }
    }

    fn memory(&mut self, shape: (Format, u32, u32, u32)) -> Result<(), String> {
        if self.memory.as_ref().is_some_and(|m| m.shape == shape) { return Ok(()); }
        self.memory = None;
        let (format, width, height, stride) = shape;
        let size = stride as usize * height as usize;
        // SAFETY: plain system calls, whose results are checked.
        let (fd, at) = unsafe {
            let raw = libc::memfd_create(c"breteus-screen".as_ptr(), libc::MFD_CLOEXEC);
            if raw < 0 { return Err(std::io::Error::last_os_error().to_string()); }
            let fd = OwnedFd::from_raw_fd(raw);
            if libc::ftruncate(raw, size as i64) < 0 { return Err(std::io::Error::last_os_error().to_string()); }
            let at = libc::mmap(std::ptr::null_mut(), size, libc::PROT_READ, libc::MAP_SHARED, raw, 0);
            if at == libc::MAP_FAILED { return Err(std::io::Error::last_os_error().to_string()); }
            (fd, at)
        };
        let qh = self.queue.handle();
        let pool = self.shm.create_pool(fd.as_fd(), size as i32, &qh, ());
        let buffer = pool.create_buffer(0, width as i32, height as i32, stride as i32, format, &qh, ());
        pool.destroy();
        self.memory = Some(Memory { at, size, shape, buffer });
        Ok(())
    }

    /// The next picture, or None when the time is over; the request then stays open for the next call.
    /// With `changed`, it comes as soon as something on the screen differs from the last one. `corner` reads a single pixel: enough to count pictures.
    pub fn next(&mut self, pointer: bool, changed: bool, corner: bool, time: Duration) -> Result<Option<Picture<'_>>, String> {
        let now = Instant::now();
        if self.waiting.is_none() {
            (self.state.offer, self.state.offered, self.state.flipped, self.state.done) = (None, false, false, None);
            let qh = self.queue.handle();
            let frame = if corner { self.manager.capture_output_region(0, &self.output, 0, 0, 1, 1, &qh, ()) } else { self.manager.capture_output(pointer as i32, &self.output, &qh, ()) };
            self.wait(now + Duration::from_secs(5), |s| s.offered || s.done.is_some())?;
            let Some(shape) = self.state.offer.filter(|_| self.state.done.is_none()) else { frame.destroy(); return Err("The screen was switched off or changed.".into()) };
            self.memory(shape)?;
            let buffer = &self.memory.as_ref().expect("made above").buffer;
            if changed { frame.copy_with_damage(buffer) } else { frame.copy(buffer) }
            self.waiting = Some(frame);
        }
        if !self.wait(now + time, |s| s.done.is_some())? { return Ok(None); }
        if let Some(f) = self.waiting.take() { f.destroy(); }
        if self.state.done != Some(true) { return Err("The screen was switched off or changed.".into()); }
        let m = self.memory.as_ref().expect("a picture was written into it");
        let (format, width, height, stride) = m.shape;
        // SAFETY: the mapping has this size, and the compositor is done with it.
        let data = unsafe { std::slice::from_raw_parts(m.at as *const u8, m.size) };
        Ok(Some(Picture { data, width: width as usize, height: height as usize, stride: stride as usize, format, flipped: self.state.flipped }))
    }
}

impl Dispatch<ZwlrScreencopyFrameV1, ()> for State {
    fn event(state: &mut Self, _: &ZwlrScreencopyFrameV1, event: frame::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match event {
            frame::Event::Buffer { format: WEnum::Value(format), width, height, stride } => { state.offer.get_or_insert((format, width, height, stride)); }
            frame::Event::BufferDone => state.offered = true,
            frame::Event::Flags { flags: WEnum::Value(f) } => state.flipped = f.contains(frame::Flags::YInvert),
            frame::Event::Ready { .. } => state.done = Some(true),
            frame::Event::Failed => state.done = Some(false),
            _ => {}
        }
    }
}
impl Dispatch<WlOutput, ()> for State {
    fn event(state: &mut Self, output: &WlOutput, event: wl_output::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let wl_output::Event::Name { name } = event && let Some(o) = state.outputs.iter_mut().find(|o| &o.0 == output) { o.1 = name; }
    }
}
impl Dispatch<WlRegistry, GlobalListContents> for State {
    fn event(_: &mut Self, _: &WlRegistry, _: <WlRegistry as Proxy>::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {}
}
macro_rules! silent { ($($t:ty),*) => { $(impl Dispatch<$t, ()> for State {
    fn event(_: &mut Self, _: &$t, _: <$t as Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
})* }; }
silent!(ZwlrScreencopyManagerV1, WlShm, WlShmPool, WlBuffer);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packs_rows_from_the_top() {
        // 2 by 3 pixels with a gap of 4 bytes after each row.
        let data: Vec<u8> = (0..3u8).flat_map(|y| [y, y, y, 0, y + 10, y, y, 0, 99, 99, 99, 99]).collect();
        let p = |flipped| Picture { data: &data, width: 2, height: 3, stride: 12, format: Format::Xrgb8888, flipped };
        assert_eq!(p(false).packed(2, 2), [0, 0, 0, 0, 10, 0, 0, 0, 1, 1, 1, 0, 11, 1, 1, 0]);
        assert_eq!(p(true).packed(1, 3), [2, 2, 2, 0, 1, 1, 1, 0, 0, 0, 0, 0]);
    }
}
