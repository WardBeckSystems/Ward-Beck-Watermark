# Ward-Beck Watermark

Manual: [MANUAL.md](MANUAL.md) — the panel, every control, signal flow.

Finds the **Nielsen watermark** in a stream, for the [Ward-Beck Audio Tap](https://github.com/WardBeckSystems/Ward-Beck-Audio-Tap)
(any flow, any HLS stream; shown on the XTM loudness scope) and as a **VST3 / CLAP plugin** on any track.

| Decoder | Finds | Where it comes from |
|---|---|---|
| **ID3** | the Nielsen ID3 tags (`PRIV` frames owned by `www.nielsen.com`) an encoder writes into HLS: MPEG-TS timed metadata (PMT stream type 0x15, with its PTS) or the head of a packed-audio segment. These are what Nielsen's app SDKs ([nielsenappsdk-ios](https://github.com/NielsenDigitalSDK/nielsenappsdk-ios)) read. | built in |
| **PCM** | the watermark in the audio itself (NAES II / CBET) | Nielsen's licensed decoder: **not included**. A licensee wraps it in a small library with the five functions of [`include/wbs_watermark_decoder.h`](include/wbs_watermark_decoder.h). |

The payloads are shown exactly as they come, split on `/` for reading; nothing here interprets Nielsen's codes.

## The PCM decoder slot

Build the library from the header (C ABI, `WBS_WM_ABI 1`) and put it where the Tap and the plugin look, first found wins:

1. `WBS_WATERMARK_DECODER=/path/to/libwbs_watermark_decoder.so`
2. Linux `~/.local/lib/ward-beck/libwbs_watermark_decoder.so`, macOS `~/Library/Application Support/Ward-Beck/libwbs_watermark_decoder.dylib`, Windows `%APPDATA%\Ward-Beck\wbs_watermark_decoder.dll`
3. beside the Tap's binary

Without it the PCM decoder says **NO DECODER**, and the plugin's NIELSEN lamp stays dark.

## The plugin

One module face: **NIELSEN** lamp (green while watermarks are being found), the decoder's name, the newest code broken into its
fields, the count found, and **LISTEN** (in: the track goes to the decoder). Audio passes through untouched; the decoder runs on its
own thread, never on the audio thread.

```bash
cargo test --no-default-features                 # the decoders' tests
cargo xtask bundle wbs-watermark --release       # target/bundled/wbs-watermark.vst3 and .clap
cargo run --release --features standalone --bin wbs-watermark-standalone
```

In a [WBSps.ca](https://github.com/WardBeckSystems/WBSps.ca) checkout, `python3 tools/build_plugins.py WATERMARK` builds, tests,
deploys into `~/.vst3` / `~/.clap` and loads it in REAPER.

## In the Tap

`apps/watermark` (crate `wbs-watermark`, `default-features = false`): `GET /api/watermark` lists every watch and what it found;
`POST /api/watermark` `{"flow": "<flow id>"}` watches an MXL / receiver flow, `{"hls": "<playlist URL>"}` an HLS stream,
`{"stop": "<id>"}` ends a watch.

## No connection or affiliation

This is an independent project. It has **no connection to, affiliation with, sponsorship by or endorsement from** any
company, broadcaster, standards body or project named in it, including **Nielsen**: this reads the published ID3 tag format and offers a slot for a licensee's own decoder; it includes no Nielsen code and decodes no Nielsen watermark by itself.

Those names, and any trademarks they carry, belong to their owners. They are used here only to say what this software
works with, reads or follows (a format, a protocol, a standard, a test set), which is a description, not a claim of any
relationship. Nothing here is a product of those organisations, and they do not support it: questions go to this
repository's issues, never to them.

