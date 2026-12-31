//! WAV files: 16-bit mono.
use std::{fs::File, io::{self, Seek, SeekFrom, Write}, path::Path};

pub const RATE: u32 = 48_000;
const HEADER: u32 = 44;

fn header(data: u32) -> Vec<u8> {
    let mut h = Vec::with_capacity(HEADER as usize);
    h.extend(b"RIFF");
    h.extend((HEADER - 8 + data).to_le_bytes());
    h.extend(b"WAVEfmt ");
    h.extend(16u32.to_le_bytes());
    for v in [1u16, 1] { h.extend(v.to_le_bytes()); } // PCM, one channel
    for v in [RATE, RATE * 2] { h.extend(v.to_le_bytes()); }
    for v in [2u16, 16] { h.extend(v.to_le_bytes()); }
    h.extend(b"data");
    h.extend(data.to_le_bytes());
    h
}

pub struct Writer { file: File, data: u32 }
impl Writer {
    pub fn create(path: &Path) -> io::Result<Self> {
        let mut file = File::create_new(path)?;
        file.write_all(&header(0))?;
        Ok(Self { file, data: 0 })
    }
    pub fn write(&mut self, samples: &[u8]) -> io::Result<()> {
        // shortcut: WAV ends at 4 GB, about 12 hours; write a second file if anyone records longer.
        let data = self.data.checked_add(samples.len() as u32).filter(|d| *d < u32::MAX - HEADER).ok_or_else(|| io::Error::other("The file has reached 4 GB, the most a WAV file can hold"))?;
        self.file.write_all(samples)?;
        // About once a second the length is written too, so that a crash loses no more than that.
        let second = |n: u32| n / (RATE * 2);
        if second(data) != second(self.data) { self.set_length(data)?; }
        self.data = data;
        Ok(())
    }
    fn set_length(&mut self, data: u32) -> io::Result<()> {
        self.file.seek(SeekFrom::Start(0))?;
        self.file.write_all(&header(data))?;
        self.file.seek(SeekFrom::End(0)).map(drop)
    }
    pub fn seconds(&self) -> f64 { self.data as f64 / (RATE * 2) as f64 }
    pub fn finish(&mut self) -> io::Result<()> { self.set_length(self.data)?; self.file.sync_all() }
}

/// Length of one of our own recordings.
pub fn seconds(path: &Path) -> Option<f64> { Some(path.metadata().ok()?.len().checked_sub(HEADER as u64)? as f64 / (RATE * 2) as f64) }

/// Loudness from 0 to 1, on the scale that ears use: -60 dB is 0.
pub fn level(samples: &[u8]) -> f64 {
    let n = samples.len() / 2;
    if n == 0 { return 0.0; }
    let sum: f64 = samples.chunks_exact(2).map(|s| { let v = i16::from_le_bytes([s[0], s[1]]) as f64 / 32768.0; v * v }).sum();
    (1.0 + 20.0 * (sum / n as f64).sqrt().max(1e-9).log10() / 60.0).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_a_valid_file() {
        let path = std::env::temp_dir().join(format!("breteus-{}.wav", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let mut w = Writer::create(&path).unwrap();
        for _ in 0..3 { w.write(&vec![1; RATE as usize]).unwrap(); }
        w.finish().unwrap();
        let b = std::fs::read(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        let data = 3 * RATE;
        assert_eq!((b.len() as u32, &b[..4], &b[8..16]), (HEADER + data, &b"RIFF"[..], &b"WAVEfmt "[..]));
        assert_eq!((u32::from_le_bytes(b[4..8].try_into().unwrap()), u32::from_le_bytes(b[40..44].try_into().unwrap())), (36 + data, data));
        assert_eq!(w.seconds(), 1.5);
    }

    #[test]
    fn loudness() {
        assert_eq!(level(&[0; 8]), 0.0);
        assert!(level(&[0xff, 0x7f, 0x01, 0x80]) > 0.99);
        assert!((level(&33i16.to_le_bytes()) - 0.0).abs() < 0.01);
    }
}
