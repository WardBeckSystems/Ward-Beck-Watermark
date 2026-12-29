// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The panel: one module face. The NIELSEN lamp (green while the decoder finds watermarks), the decoder, and the
//! newest code in its fields.
//!
//! Why a separate file: the drawing of the face is one job, apart from the plugin contract. plugin.rs calls
//! `default_state` and `create`.

use crate::plugin::{Telemetry, WatermarkParameters};
use nih_plug::prelude::*;
use std::sync::Arc;
use wbs_panel::egui::{self, Frame};
use wbs_panel::nih_plug_egui::{create_egui_editor, EguiState};
use wbs_panel::{ink, Button, Face, Led, Size};

/// The length of the face, in panel units. Why: `Face::fit` scales the face to the window.
const FACE_LENGTH: f32 = 702.0;
/// The time that the lamp stays on after the last detection, in milliseconds. Why: a code comes only each few seconds.
const LIVE_MILLISECONDS: u64 = 15_000;
/// The largest number of characters in one line of text. Why: the text must fit the narrow face.
const LINE: usize = 18;

/// Gives the default size of the panel window (214 × 893). Why: the parameters keep the window state.
pub fn default_state() -> Arc<EguiState> {
    EguiState::from_size(214, 893)
}

/// Makes the egui editor that draws the face each 250 milliseconds. Why: `Plugin::editor` gives it to the host.
pub fn create(parameters: Arc<WatermarkParameters>, telemetry: Arc<Telemetry>) -> Option<Box<dyn Editor>> {
    create_egui_editor(parameters.editor_state.clone(), (), |_, _| {}, move |context, setter, _| {
        egui::CentralPanel::default().frame(Frame::NONE.fill(ink::RACK)).show(context, |ui| {
            let face = Face::fit(ui.max_rect().shrink(8.0), FACE_LENGTH);
            face.panel(ui.painter(), "WM");
            draw(ui, &face, setter, &parameters, &telemetry);
        });
        context.request_repaint_after(std::time::Duration::from_millis(250));
    })
}

/// Breaks `text` into lines of at most `line_width` characters, between words. A word longer than a line (a code, a
/// path) is cut. Why: the status and the codes must fit the face.
fn wrap(text: &str, line_width: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        let line_length = line.chars().count();
        if line_length > 0 && line_length + 1 + word.chars().count() <= line_width { line.push(' '); line.push_str(word); continue; }
        if line_length > 0 { out.push(std::mem::take(&mut line)); }
        let characters: Vec<char> = word.chars().collect();
        let mut pieces = characters.chunks(line_width).map(|piece| piece.iter().collect::<String>()).collect::<Vec<_>>();
        line = pieces.pop().unwrap_or_default();
        out.extend(pieces);
    }
    if !line.is_empty() { out.push(line); }
    out
}

/// Draws the face: LISTEN, the NIELSEN lamp, the decoder status, the newest code and the count.
/// Why: `create` calls it for each frame.
fn draw(ui: &mut egui::Ui, face: &Face, setter: &ParamSetter, parameters: &WatermarkParameters, telemetry: &Telemetry) {
    face.push(ui, setter, &parameters.listen, 100.0, face.width / 2.0, Size::Large, Button::White);
    let painter = ui.painter();
    let middle = face.width / 2.0;
    let found = telemetry.found.lock().map(|detections| detections.clone()).unwrap_or_default();
    let last = found.last();
    let live = last.is_some_and(|detection| crate::now_milliseconds().saturating_sub(detection.at_milliseconds) < LIVE_MILLISECONDS);

    face.text(painter, 640.0, middle, "NIELSEN", 13.0, ink::LABEL);
    face.led(painter, 612.0, middle, Led::Green, live);

    let status = telemetry.status.lock().map(|text| text.clone()).unwrap_or_default();
    let active = telemetry.active.load(std::sync::atomic::Ordering::Relaxed);
    // Without a decoder, show why: not installed, or the library that did not load and its error (pcm.rs `loaded`).
    let lines: Vec<String> = if active { wrap(&status, LINE).into_iter().take(2).collect() } else {
        std::iter::once("NO DECODER".to_string()).chain(wrap(&status.to_uppercase(), LINE).into_iter().take(3)).collect()
    };
    for (line_index, line) in lines.iter().enumerate() {
        face.text(painter, 584.0 - line_index as f32 * 12.0, middle, line, 8.5, if active { ink::TINY } else { ink::SUB });
    }

    face.text(painter, 128.0, middle, "LISTEN", 9.0, ink::LABEL);
    let Some(detection) = last else { return };
    face.text(painter, 540.0, middle, &detection.system, 11.0, ink::LABEL);
    let mut vertical_position = 518.0;
    let lines: Vec<String> = if detection.fields.is_empty() {
        wrap(&detection.code, LINE)
    } else {
        detection.fields.iter().flat_map(|field| wrap(field, LINE)).collect()
    };
    for line in lines.iter().take(30) {
        face.text(painter, vertical_position, middle, line, 8.5, ink::TINY);
        vertical_position -= 13.0;
        if vertical_position < 160.0 {
            break;
        }
    }
    face.text(painter, 72.0, middle, &format!("{} FOUND", found.len()), 8.5, ink::SUB);
}
