// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (1@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The panel: one module face. NIELSEN lamp (green while a watermark is being found), the
//! decoder, and the newest code broken into its fields.

use crate::plugin::{Telemetry, WatermarkParams};
use nih_plug::prelude::*;
use std::sync::Arc;
use wbs_panel::egui::{self, Frame};
use wbs_panel::nih_plug_egui::{create_egui_editor, EguiState};
use wbs_panel::{ink, Button, Face, Led, Size};

const LEN: f32 = 702.0;
/// The lamp stays lit this long after the last detection.
const LIVE_MS: u64 = 15_000;
const LINE: usize = 18;

pub fn default_state() -> Arc<EguiState> {
    EguiState::from_size(214, 893)
}

pub fn create(params: Arc<WatermarkParams>, tel: Arc<Telemetry>) -> Option<Box<dyn Editor>> {
    create_egui_editor(params.editor_state.clone(), (), |_, _| {}, move |ctx, setter, _| {
        egui::CentralPanel::default().frame(Frame::NONE.fill(ink::RACK)).show(ctx, |ui| {
            let face = Face::fit(ui.max_rect().shrink(8.0), LEN);
            face.panel(ui.painter(), "WM");
            draw(ui, &face, setter, &params, &tel);
        });
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
    })
}

/// `s` in lines of at most `n` characters.
/// Broken between words; a word longer than a line (a code, a path) is cut.
fn wrap(s: &str, n: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut line = String::new();
    for w in s.split_whitespace() {
        let wl = line.chars().count();
        if wl > 0 && wl + 1 + w.chars().count() <= n { line.push(' '); line.push_str(w); continue; }
        if wl > 0 { out.push(std::mem::take(&mut line)); }
        let cs: Vec<char> = w.chars().collect();
        let mut k = cs.chunks(n).map(|c| c.iter().collect::<String>()).collect::<Vec<_>>();
        line = k.pop().unwrap_or_default();
        out.extend(k);
    }
    if !line.is_empty() { out.push(line); }
    out
}

fn draw(ui: &mut egui::Ui, f: &Face, setter: &ParamSetter, params: &WatermarkParams, t: &Telemetry) {
    f.push(ui, setter, &params.listen, 100.0, f.width / 2.0, Size::Large, Button::White);
    let p = ui.painter();
    let mid = f.width / 2.0;
    let found = t.found.lock().map(|v| v.clone()).unwrap_or_default();
    let last = found.last();
    let live = last.is_some_and(|d| crate::now_ms().saturating_sub(d.at_ms) < LIVE_MS);

    f.text(p, 640.0, mid, "NIELSEN", 13.0, ink::LABEL);
    f.led(p, 612.0, mid, Led::Green, live);

    let status = t.status.lock().map(|s| s.clone()).unwrap_or_default();
    let active = t.active.load(std::sync::atomic::Ordering::Relaxed);
    // without a decoder, why: not installed, or the library that would not load and its error (pcm.rs loaded)
    let lines: Vec<String> = if active { wrap(&status, LINE).into_iter().take(2).collect() } else {
        std::iter::once("NO DECODER".to_string()).chain(wrap(&status.to_uppercase(), LINE).into_iter().take(3)).collect()
    };
    for (i, l) in lines.iter().enumerate() {
        f.text(p, 584.0 - i as f32 * 12.0, mid, l, 8.5, if active { ink::TINY } else { ink::SUB });
    }

    f.text(p, 128.0, mid, "LISTEN", 9.0, ink::LABEL);
    let Some(d) = last else { return };
    f.text(p, 540.0, mid, &d.system, 11.0, ink::LABEL);
    let mut y = 518.0;
    let lines: Vec<String> = if d.fields.is_empty() { wrap(&d.code, LINE) } else { d.fields.iter().flat_map(|x| wrap(x, LINE)).collect() };
    for l in lines.iter().take(30) {
        f.text(p, y, mid, l, 8.5, ink::TINY);
        y -= 13.0;
        if y < 160.0 {
            break;
        }
    }
    f.text(p, 72.0, mid, &format!("{} FOUND", found.len()), 8.5, ink::SUB);
}
