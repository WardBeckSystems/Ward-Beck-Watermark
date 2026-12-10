// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The VST3 / CLAP plugin: the audio passes untouched; a copy goes to the PCM decoder on its own
//! thread (the licensed decoder never runs on the audio thread), and the panel shows what it found.

use crate::{Detection, PcmDecoder};
use nih_plug::prelude::*;
use std::sync::mpsc::{sync_channel, SyncSender};
use std::sync::{Arc, Mutex};

/// What the panel reads.
#[derive(Default)]
pub struct Telemetry {
    /// The decoder's name, or why there is none.
    pub status: Mutex<String>,
    pub active: std::sync::atomic::AtomicBool,
    /// Newest last, at most `KEEP`.
    pub found: Mutex<Vec<Detection>>,
}

pub const KEEP: usize = 32;

#[derive(Params)]
pub struct WatermarkParams {
    #[persist = "editor-state"]
    pub editor_state: Arc<wbs_panel::nih_plug_egui::EguiState>,
    /// LISTEN in: the track goes to the decoder. Out: the decoder rests (the audio passes either way).
    #[id = "listen"]
    pub listen: BoolParam,
}

impl Default for WatermarkParams {
    fn default() -> Self {
        WatermarkParams { editor_state: crate::editor::default_state(), listen: BoolParam::new("LISTEN", true) }
    }
}

pub struct WatermarkPlugin {
    params: Arc<WatermarkParams>,
    telemetry: Arc<Telemetry>,
    feed: Option<SyncSender<Vec<Vec<f32>>>>,
}

impl Default for WatermarkPlugin {
    fn default() -> Self {
        WatermarkPlugin { params: Arc::new(WatermarkParams::default()), telemetry: Arc::new(Telemetry::default()), feed: None }
    }
}

impl Plugin for WatermarkPlugin {
    const NAME: &'static str = "WBS Watermark";
    const VENDOR: &'static str = "Ward-Beck Systems";
    const URL: &'static str = "https://ward-beck.ca";
    const EMAIL: &'static str = "info@ward-beck.ca";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[
        AudioIOLayout { main_input_channels: NonZeroU32::new(2), main_output_channels: NonZeroU32::new(2), ..AudioIOLayout::const_default() },
        AudioIOLayout { main_input_channels: NonZeroU32::new(1), main_output_channels: NonZeroU32::new(1), ..AudioIOLayout::const_default() },
    ];
    const SAMPLE_ACCURATE_AUTOMATION: bool = false;
    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> {
        crate::editor::create(self.params.clone(), self.telemetry.clone())
    }

    fn initialize(&mut self, layout: &AudioIOLayout, config: &BufferConfig, _context: &mut impl InitContext<Self>) -> bool {
        let channels = layout.main_input_channels.map(|c| c.get() as usize).unwrap_or(2);
        let sr = config.sample_rate as u32;
        let (tx, rx) = sync_channel::<Vec<Vec<f32>>>(256);
        let tel = self.telemetry.clone();
        // A new decoder per initialise; the old thread ends when its sender is dropped.
        std::thread::Builder::new()
            .name("wbs-watermark".into())
            .spawn(move || {
                let mut dec = PcmDecoder::new(sr, channels);
                *tel.status.lock().unwrap() = dec.status.clone();
                tel.active.store(dec.active(), std::sync::atomic::Ordering::Relaxed);
                for block in rx {
                    let planar: Vec<&[f32]> = block.iter().map(Vec::as_slice).collect();
                    let got = dec.push_planar(&planar, crate::now_ms());
                    if !got.is_empty() {
                        let mut f = tel.found.lock().unwrap();
                        f.extend(got);
                        let n = f.len();
                        if n > KEEP {
                            f.drain(..n - KEEP);
                        }
                    }
                }
            })
            .ok();
        self.feed = Some(tx);
        true
    }

    fn process(&mut self, buffer: &mut Buffer, _aux: &mut AuxiliaryBuffers, _context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        if let Some(tx) = &self.feed {
            if self.params.listen.value() && self.telemetry.active.load(std::sync::atomic::Ordering::Relaxed) {
                let block: Vec<Vec<f32>> = buffer.as_slice_immutable().iter().map(|c| c.to_vec()).collect();
                let _ = tx.try_send(block); // a full queue drops a block rather than stall the audio
            }
        }
        ProcessStatus::Normal
    }
}

impl ClapPlugin for WatermarkPlugin {
    const CLAP_ID: &'static str = "ca.ward-beck.watermark";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Finds the Nielsen audio watermark in the track (with Nielsen's licensed decoder)");
    const CLAP_MANUAL_URL: Option<&'static str> = Some("https://github.com/WardBeckSystems/Ward-Beck-Watermark");
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Analyzer, ClapFeature::Stereo, ClapFeature::Mono];
}

impl Vst3Plugin for WatermarkPlugin {
    const VST3_CLASS_ID: [u8; 16] = *b"WBS-Watermark-01";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Analyzer];
}

nih_export_clap!(WatermarkPlugin);
nih_export_vst3!(WatermarkPlugin);
