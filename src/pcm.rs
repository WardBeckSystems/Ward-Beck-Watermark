// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (1@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The PCM decoder slot: Nielsen's licensed audio watermark decoder, loaded at run time through
//! the five-function C ABI in include/wbs_watermark_decoder.h. Nothing of Nielsen's is built in.

use crate::Detection;
use std::ffi::{c_char, c_void, CStr};
use std::path::PathBuf;
use std::sync::OnceLock;

pub const ABI: u32 = 1;

#[repr(C)]
#[derive(Clone, Copy)]
struct RawDetection {
    system: [c_char; 16],
    code: [c_char; 128],
    offset_s: f64,
    confidence: f32,
}

type AbiFn = unsafe extern "C" fn() -> u32;
type NameFn = unsafe extern "C" fn() -> *const c_char;
type OpenFn = unsafe extern "C" fn(u32, u32) -> *mut c_void;
type PushFn = unsafe extern "C" fn(*mut c_void, *const f32, u32, *mut RawDetection, i32) -> i32;
type CloseFn = unsafe extern "C" fn(*mut c_void);

struct Lib {
    _lib: libloading::Library,
    name: String,
    path: String,
    open: OpenFn,
    push: PushFn,
    close: CloseFn,
}

fn lib_file() -> &'static str {
    if cfg!(target_os = "windows") {
        "wbs_watermark_decoder.dll"
    } else if cfg!(target_os = "macos") {
        "libwbs_watermark_decoder.dylib"
    } else {
        "libwbs_watermark_decoder.so"
    }
}

/// Where the decoder is looked for, in order.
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

/// Why there is no decoder, or None when one is loaded.
static LOADED: OnceLock<Result<Lib, String>> = OnceLock::new();

fn load_from(path: &std::path::Path) -> Result<Lib, String> {
    // SAFETY: loading a library runs its initialisers; the library is the licensee's own,
    // named by the user (environment or the Ward-Beck folder).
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

/// The loaded decoder's name and path, or why there is none.
pub fn decoder() -> Result<(String, String), String> {
    loaded().as_ref().map(|l| (l.name.clone(), l.path.clone())).map_err(Clone::clone)
}

/// What a PCM stream is fed to: the licensed library, or a stand-in (tests).
pub trait Backend: Send {
    /// Interleaved frames in; detections out.
    fn push(&mut self, interleaved: &[f32], frames: usize) -> Vec<(String, String, f64, f32)>;
}

struct LibBackend {
    h: *mut c_void,
    lib: &'static Lib,
}

// SAFETY: the handle is used by one stream at a time (it moves with its PcmDecoder).
unsafe impl Send for LibBackend {}

impl Backend for LibBackend {
    fn push(&mut self, interleaved: &[f32], frames: usize) -> Vec<(String, String, f64, f32)> {
        let mut raw = [RawDetection { system: [0; 16], code: [0; 128], offset_s: 0.0, confidence: -1.0 }; 8];
        // SAFETY: the ABI in include/wbs_watermark_decoder.h; buffers sized as passed.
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
    fn drop(&mut self) {
        // SAFETY: opened by this library's wbs_wm_open, closed once.
        unsafe { (self.lib.close)(self.h) }
    }
}

/// One stream's PCM decoder.
pub struct PcmDecoder {
    backend: Option<Box<dyn Backend>>,
    channels: usize,
    sample_rate: u32,
    frames_in: u64,
    scratch: Vec<f32>,
    pub status: String,
}

impl PcmDecoder {
    /// A decoder for `channels` at `sample_rate`; without the licensed library it only says so.
    pub fn new(sample_rate: u32, channels: usize) -> Self {
        let (backend, status): (Option<Box<dyn Backend>>, String) = match loaded() {
            Ok(lib) => {
                // SAFETY: the ABI's open.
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

    /// A decoder over any backend (tests, or another decoder built in later).
    pub fn with_backend(sample_rate: u32, channels: usize, b: Box<dyn Backend>, name: &str) -> Self {
        PcmDecoder { backend: Some(b), channels: channels.max(1), sample_rate, frames_in: 0, scratch: Vec::new(), status: name.into() }
    }

    pub fn active(&self) -> bool {
        self.backend.is_some()
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    pub fn channels(&self) -> usize {
        self.channels
    }

    /// Feed planar audio (one slice per channel, equal lengths). Returns what was found.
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

    /// Seconds of audio fed so far.
    pub fn seconds_in(&self) -> f64 {
        self.frames_in as f64 / self.sample_rate.max(1) as f64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Stands in for a decoder: reports one detection once a second of audio has gone by.
    struct EverySecond {
        sr: usize,
        seen: usize,
    }
    impl Backend for EverySecond {
        fn push(&mut self, il: &[f32], frames: usize) -> Vec<(String, String, f64, f32)> {
            assert_eq!(il.len(), frames * 2);
            let before = self.seen / self.sr;
            self.seen += frames;
            (before..self.seen / self.sr).map(|s| ("TEST".into(), format!("{}", s + 1), (s + 1) as f64, -1.0)).collect()
        }
    }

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
