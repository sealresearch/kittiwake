//! Sound for `ears.rs`: the microphone, or a file in its place for tests.
//! Both give samples of 16 bits, mono, 16,000 a second.

use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::Relaxed},
        mpsc::{Receiver, Sender, channel},
    },
    time::Duration,
};

pub const RATE: usize = 16_000;

#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    Microphone,
    /// A WAV file, played at the speed of speech (`--hear`).
    File(PathBuf),
}

/// Sound as it comes in. Dropping it closes the microphone.
pub struct Sound {
    pub pieces: Receiver<Result<Vec<i16>, String>>,
    stop: Arc<AtomicBool>,
}

impl Drop for Sound {
    fn drop(&mut self) {
        self.stop.store(true, Relaxed);
    }
}

pub fn open(from: Source) -> Sound {
    let (tx, pieces) = channel();
    let stop = Arc::new(AtomicBool::new(false));
    let s = stop.clone();
    std::thread::spawn(move || {
        let end = match &from {
            Source::Microphone => microphone(&tx, &s),
            Source::File(p) => file(p, &tx, &s),
        };
        if let Err(e) = end {
            let _ = tx.send(Err(e));
        }
    });
    Sound { pieces, stop }
}

fn file(p: &Path, tx: &Sender<Result<Vec<i16>, String>>, stop: &AtomicBool) -> Result<(), String> {
    let all = wav(&std::fs::read(p).map_err(|e| format!("Can't read {}: {e}", p.display()))?)?;
    const PIECE: usize = RATE / 50;
    // then silence, as after a person has spoken
    for k in 0.. {
        if stop.load(Relaxed) {
            break;
        }
        let mut piece = all.iter().skip(k * PIECE).take(PIECE).copied().collect::<Vec<_>>();
        piece.resize(PIECE, 0);
        if tx.send(Ok(piece)).is_err() {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    Ok(())
}

/// The samples of a WAV file that already has the right form.
pub fn wav(b: &[u8]) -> Result<Vec<i16>, String> {
    let n = |at: usize, len: usize| b.get(at..at + len).map(|b| b.iter().rev().fold(0usize, |n, b| n << 8 | *b as usize)).unwrap_or(0);
    if b.get(..4) != Some(b"RIFF") || b.get(8..12) != Some(b"WAVE") {
        return Err("That isn't a WAV file.".into());
    }
    let (mut at, mut fits) = (12, false);
    while at + 8 <= b.len() {
        let (id, len) = (&b[at..at + 4], n(at + 4, 4));
        if id == b"fmt " {
            fits = n(at + 10, 2) == 1 && n(at + 12, 4) == RATE && n(at + 22, 2) == 16;
        }
        if id == b"data" {
            if !fits {
                return Err("The file should be mono, 16 bits and 16,000 samples a second.".into());
            }
            let end = (at + 8 + len).min(b.len());
            return Ok(b[at + 8..end].as_chunks::<2>().0.iter().map(|s| i16::from_le_bytes(*s)).collect());
        }
        at += 8 + len + len % 2;
    }
    Err("There's no sound in that file.".into())
}

/// The microphone that Windows uses by default. Windows itself turns its sound
/// into the form Cheep wants.
#[cfg(target_os = "windows")]
fn microphone(tx: &Sender<Result<Vec<i16>, String>>, stop: &AtomicBool) -> Result<(), String> {
    use windows::Win32::{
        Media::Audio::{
            AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
            AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, IAudioCaptureClient, IAudioClient, IMMDeviceEnumerator,
            MMDeviceEnumerator, WAVE_FORMAT_PCM, WAVEFORMATEX, eCapture, eConsole,
        },
        System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx},
    };
    let why = |e: windows::core::Error| match e.code().0 as u32 {
        0x8007_0490 => "I can't find a microphone.".to_string(),
        0x8007_0005 => "Windows keeps the microphone off for Kittiwake. You can turn it on in Settings, Privacy & security, Microphone.".into(),
        0x8889_0004 => "The microphone went away.".into(),
        0x8889_000A => "Another program has the microphone to itself.".into(),
        _ => format!("The microphone doesn't work: {}", e.message()),
    };
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(why)?;
        let client: IAudioClient =
            all.GetDefaultAudioEndpoint(eCapture, eConsole).and_then(|d| d.Activate(CLSCTX_ALL, None)).map_err(why)?;
        let form = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_PCM as u16,
            nChannels: 1,
            nSamplesPerSec: RATE as u32,
            nAvgBytesPerSec: RATE as u32 * 2,
            nBlockAlign: 2,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        // room for a fifth of a second, counted in 100 ns
        client
            .Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
                2_000_000,
                0,
                &form,
                None,
            )
            .map_err(why)?;
        let from: IAudioCaptureClient = client.GetService().map_err(why)?;
        client.Start().map_err(why)?;
        let mut end = Ok(());
        'on: while !stop.load(Relaxed) {
            std::thread::sleep(Duration::from_millis(10));
            loop {
                let (mut data, mut n, mut flags) = (std::ptr::null_mut(), 0, 0);
                match from.GetNextPacketSize() {
                    Ok(0) => break,
                    Ok(_) => {}
                    Err(e) => {
                        end = Err(why(e));
                        break 'on;
                    }
                }
                if let Err(e) = from.GetBuffer(&mut data, &mut n, &mut flags, None, None) {
                    end = Err(why(e));
                    break 'on;
                }
                let silent = data.is_null() || flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0;
                let piece = if silent {
                    vec![0; n as usize]
                } else {
                    std::slice::from_raw_parts(data as *const i16, n as usize).to_vec()
                };
                let _ = from.ReleaseBuffer(n);
                if tx.send(Ok(piece)).is_err() {
                    break 'on;
                }
            }
        }
        let _ = client.Stop();
        end
    }
}

#[cfg(not(target_os = "windows"))]
fn microphone(_: &Sender<Result<Vec<i16>, String>>, _: &AtomicBool) -> Result<(), String> {
    Err("The microphone only works on Windows so far.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_wav_files() {
        let mut b = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\x3e\0\0\0\x7d\0\0\x02\0\x10\0LIST\x03\0\0\0abc\0data\x04\0\0\0".to_vec();
        b.extend([1, 0, 0xff, 0xff]);
        assert_eq!(wav(&b), Ok(vec![1, -1]));
        b[22] = 2; // stereo
        assert!(wav(&b).is_err());
        assert!(wav(b"hello").is_err());
    }

    /// Only whether sound comes in; it isn't kept. `cargo test mic -- --ignored`
    #[test]
    #[ignore]
    fn the_microphone_opens() {
        let s = open(Source::Microphone);
        let mut n = 0;
        while n < RATE / 2 {
            n += s.pieces.recv_timeout(Duration::from_secs(3)).expect("no sound came in").expect("it didn't open").len();
        }
    }
}
