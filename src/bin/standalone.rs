// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The standalone app: the plugin in a window, with no DAW (Digital Audio Workstation); audio through JACK (the
//! JACK Audio Connection Kit), or --backend dummy.
//!
//! Why a separate file: a binary needs its own entry. It builds with the feature "standalone".

/// Runs the plugin as a standalone app. Why: a test by hand of the panel with no DAW.
fn main() {
    nih_plug::nih_export_standalone::<wbs_watermark::WatermarkPlugin>();
}
