// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The PCM (Pulse-Code Modulation) decoder slot: Nielsen's licensed audio watermark decoder. The crate loads it at run
//! time through the five-function C ABI (Application Binary Interface) in include/wbs_watermark_decoder.h. Nothing of Nielsen's is built in.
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
    /// `offset_s` in the header.
    offset_seconds: f64,
    confidence: f32,
}

/// `wbs_wm_abi`: gives the ABI version.
type AbiFunction = unsafe extern "C" fn() -> u32;
/// `wbs_wm_name`: gives the name of the decoder.
type NameFunction = unsafe extern "C" fn() -> *const c_char;
/// `wbs_wm_open`: opens a decoder for (sample rate, channels).
type OpenFunction = unsafe extern "C" fn(u32, u32) -> *mut c_void;
/// `wbs_wm_push`: gives interleaved frames, gets detections.
type PushFunction = unsafe extern "C" fn(*mut c_void, *const f32, u32, *mut RawDetection, i32) -> i32;
/// `wbs_wm_close`: closes a decoder.
type CloseFunction = unsafe extern "C" fn(*mut c_void);

/// The loaded library, its name, its path and its functions. Why: the library stays loaded while the functions are
/// in use.
struct LoadedLibrary {
    _library: libloading::Library,
    name: String,
    path: String,
    open: OpenFunction,
    push: PushFunction,
    close: CloseFunction,
}

/// Gives the file name of the library on this operating system. Why: each operating system has its own library name.
fn library_file_name() -> &'static str {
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
    let mut paths = Vec::new();
    if let Some(named_path) = std::env::var_os("WBS_WATERMARK_DECODER") {
        paths.push(PathBuf::from(named_path));
    }
    let home = std::env::var_os("HOME").map(PathBuf::from);
    if cfg!(target_os = "windows") {
        if let Some(application_data) = std::env::var_os("APPDATA") {
            paths.push(PathBuf::from(application_data).join("Ward-Beck").join(library_file_name()));
        }
    } else if cfg!(target_os = "macos") {
        if let Some(home_folder) = &home {
            paths.push(home_folder.join("Library/Application Support/Ward-Beck").join(library_file_name()));
        }
    } else if let Some(home_folder) = &home {
        paths.push(home_folder.join(".local/lib/ward-beck").join(library_file_name()));
    }
    if let Ok(executable) = std::env::current_exe() {
        if let Some(executable_folder) = executable.parent() {
            paths.push(executable_folder.join(library_file_name()));
        }
    }
    paths
}

/// The loaded library, or the reason why there is none. Why: the crate tries the load one time only.
static LOADED: OnceLock<Result<LoadedLibrary, String>> = OnceLock::new();

/// Loads the library at `path` and checks its ABI. Gives the reason when it fails.
/// Why: `loaded` tries each search path.
fn load_from(path: &std::path::Path) -> Result<LoadedLibrary, String> {
    // SAFETY: the load of a library runs its initialisers. The library is the licensee's own, and the user names it
    // (the environment or the Ward-Beck folder).
    unsafe {
        let library = libloading::Library::new(path).map_err(|error| format!("{}: {error}", path.display()))?;
        let abi_version: AbiFunction = *library.get::<AbiFunction>(b"wbs_wm_abi\0").map_err(|error| error.to_string())?;
        let spoken = abi_version();
        if spoken != ABI {
            return Err(format!("{}: ABI {spoken}, this build speaks {ABI}", path.display()));
        }
        let name: NameFunction = *library.get::<NameFunction>(b"wbs_wm_name\0").map_err(|error| error.to_string())?;
        let open: OpenFunction = *library.get::<OpenFunction>(b"wbs_wm_open\0").map_err(|error| error.to_string())?;
        let push: PushFunction = *library.get::<PushFunction>(b"wbs_wm_push\0").map_err(|error| error.to_string())?;
        let close: CloseFunction = *library.get::<CloseFunction>(b"wbs_wm_close\0").map_err(|error| error.to_string())?;
        let name_pointer = name();
        let name = if name_pointer.is_null() { "decoder".into() } else { CStr::from_ptr(name_pointer).to_string_lossy().into_owned() };
        Ok(LoadedLibrary { _library: library, name, path: path.display().to_string(), open, push, close })
    }
}

/// Gives the library: the first search path that loads. Why: each `PcmDecoder::new` needs it.
fn loaded() -> &'static Result<LoadedLibrary, String> {
    LOADED.get_or_init(|| {
        let mut failures = Vec::new();
        for path in search_paths() {
            if !path.exists() {
                continue;
            }
            match load_from(&path) {
                Ok(library) => return Ok(library),
                Err(reason) => failures.push(reason),
            }
        }
        Err(if failures.is_empty() { "library not installed".into() } else { failures.join("; ") })
    })
}

/// Gives the name and the path of the loaded decoder, or the reason why there is none.
/// Why: the Tap and the panel tell the user if the decoder is missing.
pub fn decoder() -> Result<(String, String), String> {
    loaded().as_ref().map(|library| (library.name.clone(), library.path.clone())).map_err(Clone::clone)
}

/// What a PCM stream goes to: the licensed library, or a stand-in (tests). Why: the tests need a decoder without the
/// licensed library.
pub trait Backend: Send {
    /// Takes interleaved frames and gives the detections: (system, code, offset in seconds, confidence).
    fn push(&mut self, interleaved: &[f32], frames: usize) -> Vec<(String, String, f64, f32)>;
}

/// The backend of the licensed library: one open decoder handle. Why: each stream has its own handle.
struct LibraryBackend {
    handle: *mut c_void,
    library: &'static LoadedLibrary,
}

// SAFETY: one stream at a time uses the handle (it moves with its PcmDecoder).
unsafe impl Send for LibraryBackend {}

impl Backend for LibraryBackend {
    /// Calls `wbs_wm_push` with up to 8 detections. Why: the ABI gives the detections in a fixed array.
    fn push(&mut self, interleaved: &[f32], frames: usize) -> Vec<(String, String, f64, f32)> {
        let mut raw = [RawDetection { system: [0; 16], code: [0; 128], offset_seconds: 0.0, confidence: -1.0 }; 8];
        // SAFETY: the ABI in include/wbs_watermark_decoder.h. The arrays have the sizes that the call gives.
        let detection_count = unsafe {
            (self.library.push)(self.handle, interleaved.as_ptr(), frames as u32, raw.as_mut_ptr(), raw.len() as i32)
        };
        let text_of = |characters: &[c_char]| {
            let bytes: Vec<u8> = characters.iter().take_while(|&&character| character != 0).map(|&character| character as u8).collect();
            String::from_utf8_lossy(&bytes).into_owned()
        };
        raw.iter()
            .take(detection_count.clamp(0, raw.len() as i32) as usize)
            .map(|raw_detection| {
                (text_of(&raw_detection.system), text_of(&raw_detection.code), raw_detection.offset_seconds, raw_detection.confidence)
            })
            .collect()
    }
}

impl Drop for LibraryBackend {
    /// Closes the decoder handle. Why: the library must free each handle that it opened.
    fn drop(&mut self) {
        // SAFETY: this library's wbs_wm_open opened the handle; it closes one time.
        unsafe { (self.library.close)(self.handle) }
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
            Ok(library) => {
                // SAFETY: the open function of the ABI.
                let handle = unsafe { (library.open)(sample_rate, channels as u32) };
                if handle.is_null() {
                    (None, format!("{} cannot take {channels} ch at {sample_rate} Hz", library.name))
                } else {
                    (Some(Box::new(LibraryBackend { handle, library })), library.name.clone())
                }
            }
            Err(reason) => (None, reason.clone()),
        };
        PcmDecoder { backend, channels: channels.max(1), sample_rate, frames_in: 0, scratch: Vec::new(), status }
    }

    /// Makes a decoder over any backend (tests, or another decoder built in later). Why: the tests need a stand-in.
    pub fn with_backend(sample_rate: u32, channels: usize, backend: Box<dyn Backend>, name: &str) -> Self {
        PcmDecoder { backend: Some(backend), channels: channels.max(1), sample_rate, frames_in: 0, scratch: Vec::new(), status: name.into() }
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
    pub fn push_planar(&mut self, planar: &[&[f32]], now_milliseconds: u64) -> Vec<Detection> {
        let frames = planar.first().map(|channel| channel.len()).unwrap_or(0);
        self.frames_in += frames as u64;
        let Some(backend) = self.backend.as_mut() else { return Vec::new() };
        if frames == 0 {
            return Vec::new();
        }
        let channel_count = self.channels;
        self.scratch.clear();
        self.scratch.resize(frames * channel_count, 0.0);
        for (channel_index, channel_samples) in planar.iter().take(channel_count).enumerate() {
            for (frame_index, sample) in channel_samples.iter().enumerate() {
                self.scratch[frame_index * channel_count + channel_index] = *sample;
            }
        }
        backend
            .push(&self.scratch, frames)
            .into_iter()
            .map(|(system, code, offset_seconds, confidence)| Detection {
                kind: "pcm".into(),
                system,
                fields: crate::split_fields(&code),
                code,
                offset_seconds: Some(offset_seconds),
                confidence: (confidence >= 0.0).then_some(confidence),
                at_milliseconds: now_milliseconds,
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
        sample_rate: usize,
        seen: usize,
    }
    impl Backend for EverySecond {
        /// Gives one detection for each whole second of audio. Why: the test knows when a detection comes.
        fn push(&mut self, interleaved: &[f32], frames: usize) -> Vec<(String, String, f64, f32)> {
            assert_eq!(interleaved.len(), frames * 2);
            let before = self.seen / self.sample_rate;
            self.seen += frames;
            (before..self.seen / self.sample_rate)
                .map(|second| ("TEST".into(), format!("{}", second + 1), (second + 1) as f64, -1.0))
                .collect()
        }
    }

    /// Checks that planar audio goes in interleaved and that a detection comes out after 1 second.
    #[test]
    fn planar_goes_in_interleaved_and_detections_come_out() {
        let mut decoder = PcmDecoder::with_backend(48000, 2, Box::new(EverySecond { sample_rate: 48000, seen: 0 }), "test");
        let left = vec![0.0f32; 24000];
        let right = vec![0.0f32; 24000];
        assert!(decoder.push_planar(&[&left, &right], 1).is_empty());
        let got = decoder.push_planar(&[&left, &right], 2);
        assert_eq!(got.len(), 1);
        assert_eq!((got[0].system.as_str(), got[0].code.as_str(), got[0].confidence), ("TEST", "1", None));
        assert_eq!(decoder.seconds_in(), 1.0);
    }

    /// Checks that a decoder with no library is not active and gives a reason.
    #[test]
    fn without_a_library_it_says_so() {
        std::env::set_var("WBS_WATERMARK_DECODER", "/nonexistent/libwbs_watermark_decoder.so");
        let without_library = PcmDecoder::new(48000, 2);
        if decoder().is_err() {
            assert!(!without_library.active());
            assert!(!without_library.status.is_empty());
        }
    }
}
