// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The PCM decoder slot: Nielsen's licensed audio watermark decoder. The crate loads it at run time through the
//! five-function C ABI in include/wbs_watermark_decoder.h. Nothing of Nielsen's is built in.
//!
//! Why a separate file: the load of the library and the decoder of one stream are one job. The Tap's flow watch and
//! plugin.rs use `PcmDecoder`; the Tap shows `decoder` and `search_paths`.

use crate::Detection;
use std::ffi::{c_char, c_void, CStr};
use std::path::PathBuf;
use std::sync::OnceLock;

/// The ABI version that this build speaks (`WBS_WM_ABI` in the header). Why: a library with another ABI is refused.
pub const ABI: u32 = 1;

/// One detection as the C ABI gives it. Why: `wbs_wm_push` fills an array of these.
#[repr(C)]
#[derive(Clone, Copy)]
struct RawDetection {
    system: [c_char; 16],
    code: [c_char; 128],
    offset_s: f64,
    confidence: f32,
}

/// `wbs_wm_abi`: gives the ABI version.
type AbiFn = unsafe extern "C" fn() -> u32;
/// `wbs_wm_name`: gives the name of the decoder.
type NameFn = unsafe extern "C" fn() -> *const c_char;
/// `wbs_wm_open`: opens a decoder for (sample rate, channels).
type OpenFn = unsafe extern "C" fn(u32, u32) -> *mut c_void;
/// `wbs_wm_push`: gives interleaved frames, gets detections.
type PushFn = unsafe extern "C" fn(*mut c_void, *const f32, u32, *mut RawDetection, i32) -> i32;
/// `wbs_wm_close`: closes a decoder.
type CloseFn = unsafe extern "C" fn(*mut c_void);

/// The loaded library, its name, its path and its functions. Why: the library stays loaded while the functions are
/// in use.
struct Lib {
    _lib: libloading::Library,
    name: String,
    path: String,
    open: OpenFn,
    push: PushFn,
    close: CloseFn,
}

/// Gives the file name of the library on this OS. Why: each OS has its own library name.
fn lib_file() -> &'static str {
    if cfg!(target_os = "windows") {
        "wbs_watermark_decoder.dll"
    } else if cfg!(target_os = "macos") {
        "libwbs_watermark_decoder.dylib"
    } else {
        "libwbs_watermark_decoder.so"
    }
}

/// Gives the paths where the crate looks for the decoder, in order. Why: the Tap shows them, so that a licensee knows
/// where to put the library.
pub fn search_paths() -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Some(p) = std::env::var_os("WBS_WATERMARK_DECODER") {
        v.push(PathBuf::from(p));
    }
    let home = std::env::var_os("HOME").map(PathBuf::from);
    if cfg!(target_os = "windows") {
        if let Some(a) = std::env::var_os("APPDATA") {
            v.push(PathBuf::from(a).join("Ward-Beck").join(lib_file()));
        }
    } else if cfg!(target_os = "macos") {
        if let Some(h) = &home {
            v.push(h.join("Library/Application Support/Ward-Beck").join(lib_file()));
        }
    } else if let Some(h) = &home {
        v.push(h.join(".local/lib/ward-beck").join(lib_file()));
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(d) = exe.parent() {
            v.push(d.join(lib_file()));
        }
    }
    v
}

/// The loaded library, or the reason why there is none. Why: the crate tries the load one time only.
static LOADED: OnceLock<Result<Lib, String>> = OnceLock::new();

/// Loads the library at `path` and checks its ABI. Gives the reason when it fails.
/// Why: `loaded` tries each search path.
fn load_from(path: &std::path::Path) -> Result<Lib, String> {
    // SAFETY: the load of a library runs its initialisers. The library is the licensee's own, and the user names it
    // (the environment or the Ward-Beck folder).
    unsafe {
        let lib = libloading::Library::new(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let abi: AbiFn = *lib.get::<AbiFn>(b"wbs_wm_abi\0").map_err(|e| e.to_string())?;
        let got = abi();
        if got != ABI {
            return Err(format!("{}: ABI {got}, this build speaks {ABI}", path.display()));
        }
        let name: NameFn = *lib.get::<NameFn>(b"wbs_wm_name\0").map_err(|e| e.to_string())?;
        let open: OpenFn = *lib.get::<OpenFn>(b"wbs_wm_open\0").map_err(|e| e.to_string())?;
        let push: PushFn = *lib.get::<PushFn>(b"wbs_wm_push\0").map_err(|e| e.to_string())?;
        let close: CloseFn = *lib.get::<CloseFn>(b"wbs_wm_close\0").map_err(|e| e.to_string())?;
        let n = name();
        let name = if n.is_null() { "decoder".into() } else { CStr::from_ptr(n).to_string_lossy().into_owned() };
        Ok(Lib { _lib: lib, name, path: path.display().to_string(), open, push, close })
    }
}

/// Gives the library: the first search path that loads. Why: each `PcmDecoder::new` needs it.
fn loaded() -> &'static Result<Lib, String> {
    LOADED.get_or_init(|| {
        let mut why = Vec::new();
        for p in search_paths() {
            if !p.exists() {
                continue;
            }
            match load_from(&p) {
                Ok(l) => return Ok(l),
                Err(e) => why.push(e),
            }
        }
        Err(if why.is_empty() { "library not installed".into() } else { why.join("; ") })
    })
}

/// Gives the name and the path of the loaded decoder, or the reason why there is none.
/// Why: the Tap and the panel tell the user if the decoder is missing.
pub fn decoder() -> Result<(String, String), String> {
    loaded().as_ref().map(|l| (l.name.clone(), l.path.clone())).map_err(Clone::clone)
}

/// What a PCM stream goes to: the licensed library, or a stand-in (tests). Why: the tests need a decoder without the
/// licensed library.
pub trait Backend: Send {
    /// Takes interleaved frames and gives the detections: (system, code, offset in s, confidence).
    fn push(&mut self, interleaved: &[f32], frames: usize) -> Vec<(String, String, f64, f32)>;
}

/// The backend of the licensed library: one open decoder handle. Why: each stream has its own handle.
struct LibBackend {
    h: *mut c_void,
    lib: &'static Lib,
}

// SAFETY: one stream at a time uses the handle (it moves with its PcmDecoder).
unsafe impl Send for LibBackend {}

impl Backend for LibBackend {
    /// Calls `wbs_wm_push` with up to 8 detections. Why: the ABI gives the detections in a fixed array.
    fn push(&mut self, interleaved: &[f32], frames: usize) -> Vec<(String, String, f64, f32)> {
        let mut raw = [RawDetection { system: [0; 16], code: [0; 128], offset_s: 0.0, confidence: -1.0 }; 8];
        // SAFETY: the ABI in include/wbs_watermark_decoder.h. The buffers have the sizes that the call gives.
        let n = unsafe { (self.lib.push)(self.h, interleaved.as_ptr(), frames as u32, raw.as_mut_ptr(), raw.len() as i32) };
        let cs = |b: &[c_char]| {
            let bytes: Vec<u8> = b.iter().take_while(|&&c| c != 0).map(|&c| c as u8).collect();
            String::from_utf8_lossy(&bytes).into_owned()
        };
        raw.iter()
            .take(n.clamp(0, raw.len() as i32) as usize)
            .map(|r| (cs(&r.system), cs(&r.code), r.offset_s, r.confidence))
            .collect()
    }
}

impl Drop for LibBackend {
    /// Closes the decoder handle. Why: the library must free each handle that it opened.
    fn drop(&mut self) {
        // SAFETY: this library's wbs_wm_open opened the handle; it closes one time.
        unsafe { (self.lib.close)(self.h) }
    }
}

/// The PCM decoder of one stream. Why: the Tap's flow watch and the plugin feed their audio to it.
pub struct PcmDecoder {
    backend: Option<Box<dyn Backend>>,
    channels: usize,
    sample_rate: u32,
    frames_in: u64,
    scratch: Vec<f32>,
    /// The name of the decoder, or the reason why there is none.
    pub status: String,
}

impl PcmDecoder {
    /// Makes a decoder for `channels` at `sample_rate`. Without the licensed library, it only gives the reason.
    /// Why: the flow watch and the plugin make one for each stream format.
    pub fn new(sample_rate: u32, channels: usize) -> Self {
        let (backend, status): (Option<Box<dyn Backend>>, String) = match loaded() {
            Ok(lib) => {
                // SAFETY: the open function of the ABI.
                let h = unsafe { (lib.open)(sample_rate, channels as u32) };
                if h.is_null() {
                    (None, format!("{} cannot take {channels} ch at {sample_rate} Hz", lib.name))
                } else {
                    (Some(Box::new(LibBackend { h, lib })), lib.name.clone())
                }
            }
            Err(e) => (None, e.clone()),
        };
        PcmDecoder { backend, channels: channels.max(1), sample_rate, frames_in: 0, scratch: Vec::new(), status }
    }

    /// Makes a decoder over any backend (tests, or another decoder built in later). Why: the tests need a stand-in.
    pub fn with_backend(sample_rate: u32, channels: usize, b: Box<dyn Backend>, name: &str) -> Self {
        PcmDecoder { backend: Some(b), channels: channels.max(1), sample_rate, frames_in: 0, scratch: Vec::new(), status: name.into() }
    }

    /// Tells if the decoder has a backend. Why: without one, the callers do not feed it audio.
    pub fn active(&self) -> bool {
        self.backend.is_some()
    }

    /// Gives the sample rate. Why: the flow watch makes a new decoder when the rate changes.
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// Gives the number of channels. Why: the flow watch makes a new decoder when the width changes.
    pub fn channels(&self) -> usize {
        self.channels
    }

    /// Feeds planar audio (one slice for each channel, equal lengths) and gives what was found.
    /// Why: the Tap and the plugin have planar audio; the ABI takes interleaved frames.
    pub fn push_planar(&mut self, planar: &[&[f32]], now_ms: u64) -> Vec<Detection> {
        let frames = planar.first().map(|c| c.len()).unwrap_or(0);
        self.frames_in += frames as u64;
        let Some(b) = self.backend.as_mut() else { return Vec::new() };
        if frames == 0 {
            return Vec::new();
        }
        let ch = self.channels;
        self.scratch.clear();
        self.scratch.resize(frames * ch, 0.0);
        for (c, s) in planar.iter().take(ch).enumerate() {
            for (i, v) in s.iter().enumerate() {
                self.scratch[i * ch + c] = *v;
            }
        }
        b.push(&self.scratch, frames)
            .into_iter()
            .map(|(system, code, offset_s, confidence)| Detection {
                kind: "pcm".into(),
                system,
                fields: crate::split_fields(&code),
                code,
                offset_s: Some(offset_s),
                confidence: (confidence >= 0.0).then_some(confidence),
                at_ms: now_ms,
            })
            .collect()
    }

    /// Gives the seconds of audio fed until now. Why: the Tap shows it in the status of a watch.
    pub fn seconds_in(&self) -> f64 {
        self.frames_in as f64 / self.sample_rate.max(1) as f64
    }
}

/// The unit tests of the decoder with a stand-in backend.
#[cfg(test)]
mod tests {
    use super::*;

    /// A stand-in for a decoder: it gives one detection after each second of audio.
    struct EverySecond {
        sr: usize,
        seen: usize,
    }
    impl Backend for EverySecond {
        /// Gives one detection for each whole second of audio. Why: the test knows when a detection comes.
        fn push(&mut self, il: &[f32], frames: usize) -> Vec<(String, String, f64, f32)> {
            assert_eq!(il.len(), frames * 2);
            let before = self.seen / self.sr;
            self.seen += frames;
            (before..self.seen / self.sr).map(|s| ("TEST".into(), format!("{}", s + 1), (s + 1) as f64, -1.0)).collect()
        }
    }

    /// Checks that planar audio goes in interleaved and that a detection comes out after 1 s.
    #[test]
    fn planar_goes_in_interleaved_and_detections_come_out() {
        let mut d = PcmDecoder::with_backend(48000, 2, Box::new(EverySecond { sr: 48000, seen: 0 }), "test");
        let l = vec![0.0f32; 24000];
        let r = vec![0.0f32; 24000];
        assert!(d.push_planar(&[&l, &r], 1).is_empty());
        let got = d.push_planar(&[&l, &r], 2);
        assert_eq!(got.len(), 1);
        assert_eq!((got[0].system.as_str(), got[0].code.as_str(), got[0].confidence), ("TEST", "1", None));
        assert_eq!(d.seconds_in(), 1.0);
    }

    /// Checks that a decoder with no library is not active and gives a reason.
    #[test]
    fn without_a_library_it_says_so() {
        std::env::set_var("WBS_WATERMARK_DECODER", "/nonexistent/libwbs_watermark_decoder.so");
        let d = PcmDecoder::new(48000, 2);
        if decoder().is_err() {
            assert!(!d.active());
            assert!(!d.status.is_empty());
        }
    }
}
