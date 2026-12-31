//! Screen recordings: pictures from the compositor and sound from PipeWire, as H.264 and AAC in an MP4 file.
use crate::screen::{Picture, Screen};
use breteus_ui::async_channel::{Receiver, Sender, unbounded};
use gstreamer::{self as gst, prelude::*};
use std::{path::{Path, PathBuf}, sync::{Arc, atomic::{AtomicBool, Ordering}}, time::{Duration, Instant}};
use wayland_client::protocol::wl_shm::Format;

pub struct Settings { pub screen: String, pub sound: bool, pub microphone: bool, pub pointer: bool, pub frame_rate: u32, pub to: PathBuf }
pub enum News { Seconds(u64), Finished(Result<(), String>) }

/// A running recording.
pub struct Take { stop: Arc<AtomicBool>, muted: Arc<AtomicBool>, pub microphone: bool }
impl Take {
    pub fn stop(&self) { self.stop.store(true, Ordering::Relaxed); }
    /// Returns whether the microphone is muted now.
    pub fn mute(&self) -> bool { !self.muted.fetch_xor(true, Ordering::Relaxed) }
}

/// Less free space than this ends a recording. The live session keeps files in memory, which must not run out.
const RESERVE: u64 = 300_000_000;
fn free(at: &Path) -> u64 {
    use std::os::unix::ffi::OsStrExt;
    let Ok(path) = std::ffi::CString::new(at.as_os_str().as_bytes()) else { return 0 };
    // SAFETY: a valid path, and a structure that the call fills in.
    unsafe { let mut s: libc::statvfs = std::mem::zeroed(); if libc::statvfs(path.as_ptr(), &mut s) != 0 { return 0; } s.f_bavail * s.f_frsize }
}

pub fn record(s: Settings) -> (Take, Receiver<News>) {
    let take = Take { stop: Arc::default(), muted: Arc::default(), microphone: s.microphone };
    let (stop, muted, (tx, rx)) = (take.stop.clone(), take.muted.clone(), unbounded());
    std::thread::spawn(move || {
        let r = run(&s, &stop, &muted, &tx);
        // Nothing useful is in a file that never got its first picture.
        if r.is_err() && std::fs::metadata(&s.to).is_ok_and(|m| m.len() < 4096) { let _ = std::fs::remove_file(&s.to); }
        let _ = tx.send_blocking(News::Finished(r));
    });
    (take, rx)
}

/// GStreamer's name for the order of the colours.
pub fn layout(f: Format) -> Option<&'static str> {
    Some(match f { Format::Xrgb8888 => "BGRx", Format::Argb8888 => "BGRA", Format::Xbgr8888 => "RGBx", Format::Abgr8888 => "RGBA", Format::Bgr888 => "RGB", Format::Rgb888 => "BGR", _ => return None })
}

fn pipeline(s: &Settings) -> String {
    // Quality stays the same and the file grows with what happens. "ultrafast" leaves the processor to the game.
    let mut line = format!("appsrc name=screen is-live=true format=time max-buffers=8 leaky-type=upstream ! videoconvert ! video/x-raw,format=I420 \
        ! x264enc speed-preset=ultrafast tune=zerolatency pass=quant quantizer=23 key-int-max={} ! queue max-size-buffers=0 max-size-bytes=0 max-size-time=5000000000 ! file. \
        mp4mux name=file fragment-duration=2000 fragment-mode=first-moov-then-finalise ! filesink name=disk", s.frame_rate * 4);
    if s.sound || s.microphone {
        // The silence keeps the sound track going while nothing plays.
        line += " audiotestsrc is-live=true wave=silence ! audio/x-raw,rate=48000,channels=2 ! audiomixer name=sound latency=400000000 ! audioconvert ! avenc_aac bitrate=160000 ! aacparse ! queue max-size-buffers=0 max-size-bytes=0 max-size-time=5000000000 ! file.";
    }
    let source = |device: &str, name: &str| format!(" pulsesrc device={device} provide-clock=false buffer-time=2000000 ! queue ! audioconvert ! audioresample ! audio/x-raw,rate=48000,channels=2 ! volume name={name} ! sound.");
    if s.sound { line += &source("@DEFAULT_MONITOR@", "computer"); }
    if s.microphone { line += &source("@DEFAULT_SOURCE@", "microphone"); }
    line
}

/// H.264 stores colours for blocks of two by two, so odd sizes lose a line.
fn even(p: &Picture) -> (usize, usize) { (p.width & !1, p.height & !1) }

fn run(s: &Settings, stop: &AtomicBool, muted: &AtomicBool, tx: &Sender<News>) -> Result<(), String> {
    let folder = s.to.parent().unwrap_or(Path::new("/"));
    if free(folder) < RESERVE { return Err("There is too little free space for a recording.".into()); }
    gst::init().map_err(|e| e.to_string())?;
    let mut screen = Screen::open(&s.screen)?;
    let (mut data, size, format) = {
        let p = screen.next(s.pointer, false, false, Duration::from_secs(5))?.ok_or("The screen gave no picture.")?;
        let size = even(&p);
        (p.packed(size.0, size.1), size, p.format)
    };
    let colours = layout(format).ok_or(format!("The screen has colours of an unknown kind: {format:?}"))?;

    let line = gst::parse::launch(&pipeline(s)).map_err(|e| e.to_string())?.downcast::<gst::Pipeline>().map_err(|_| "not a pipeline")?;
    let part = |name: &str| line.by_name(name);
    part("disk").expect("named above").set_property("location", s.to.to_str().ok_or("bad file name")?);
    let source = part("screen").and_then(|e| e.downcast::<gstreamer_app::AppSrc>().ok()).expect("named above");
    // Pictures come when something changes, so there is no fixed rate.
    source.set_caps(Some(&gst::Caps::builder("video/x-raw").field("format", colours).field("width", size.0 as i32).field("height", size.1 as i32)
        .field("framerate", gst::Fraction::new(0, 1)).field("max-framerate", gst::Fraction::new(s.frame_rate as i32, 1)).build()));
    let microphone = part("microphone");
    let bus = line.bus().expect("every pipeline has one");
    let failure = |m: gst::Message| match m.view() { gst::MessageView::Error(e) => Some(e.error().to_string()), _ => None };

    let result = (|| -> Result<(), String> {
        line.set_state(gst::State::Playing).map_err(|e| bus.pop_filtered(&[gst::MessageType::Error]).and_then(failure).unwrap_or(e.to_string()))?;
        let step = Duration::from_secs(1) / s.frame_rate;
        let (began, mut shown, mut first) = (Instant::now(), 0, true);
        let _ = tx.send_blocking(News::Seconds(0));
        let mut picture = gst::Buffer::from_slice(std::mem::take(&mut data));
        loop {
            let turn = Instant::now();
            // Without a change the last picture goes out again, so that the video never lags behind the sound. The copy shares its pixels.
            // The first one starts the file; the rest carry the time at which they were on the screen.
            let mut now = picture.copy();
            now.get_mut().expect("a new copy").set_pts(if first { gst::ClockTime::ZERO } else { line.current_running_time().unwrap_or_default() });
            first = false;
            if source.push_buffer(now).is_err() { return Err(bus.timed_pop_filtered(gst::ClockTime::from_seconds(1), &[gst::MessageType::Error]).and_then(failure).unwrap_or("The recording broke off.".into())); }
            if let Some(e) = bus.pop_filtered(&[gst::MessageType::Error]).and_then(failure) { return Err(e); }
            if stop.load(Ordering::Relaxed) { return Ok(()); }
            if let Some(m) = &microphone { m.set_property("mute", muted.load(Ordering::Relaxed)); }
            let seconds = began.elapsed().as_secs();
            if seconds != shown {
                shown = seconds;
                let _ = tx.send_blocking(News::Seconds(seconds));
                if free(folder) < RESERVE { return Err("The disk is nearly full. What was recorded is saved.".into()); }
            }
            std::thread::sleep(step.saturating_sub(turn.elapsed()));
            if let Some(p) = screen.next(s.pointer, true, false, Duration::from_millis(250))? {
                if even(&p) != size || p.format != format { return Err("The size of the screen changed. What was recorded is saved.".into()); }
                picture = gst::Buffer::from_slice(p.packed(size.0, size.1));
            }
        }
    })();
    // Complete the file in either case.
    line.send_event(gst::event::Eos::new());
    let end = bus.timed_pop_filtered(gst::ClockTime::from_seconds(20), &[gst::MessageType::Eos, gst::MessageType::Error]);
    let _ = line.set_state(gst::State::Null);
    result?;
    match end { None => Err("The recording could not be completed.".into()), Some(m) => failure(m).map_or(Ok(()), Err) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_wanted_sound() {
        let s = |sound, microphone| pipeline(&Settings { screen: String::new(), sound, microphone, pointer: true, frame_rate: 30, to: PathBuf::new() });
        assert!(!s(false, false).contains("audio"));
        assert!(s(true, false).contains("@DEFAULT_MONITOR@") && !s(true, false).contains("@DEFAULT_SOURCE@"));
        assert!(!s(false, true).contains("@DEFAULT_MONITOR@") && s(false, true).contains("name=microphone"));
    }

    #[test]
    fn free_space() { assert!(free(Path::new("/")) > 0 && free(Path::new("/does/not/exist")) == 0); }
}
