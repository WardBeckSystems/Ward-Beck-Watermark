//! The xtask of the plugin: `cargo xtask bundle wbs-watermark --release` makes the VST3 (Virtual Studio
//! Technology version 3) and CLAP (CLever Audio Plug-in) bundles.
//!
//! Why a separate file: nih_plug builds its bundles with its own xtask binary.

/// Runs the nih_plug xtask. Why: the entry of `cargo xtask`.
fn main() -> nih_plug_xtask::Result<()> {
    nih_plug_xtask::main()
}
