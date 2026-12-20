# Test: Watermark

## Automated test

Run this command in this repository:

```sh
cargo test --no-default-features
```

It checks these items:

| Test | What it checks |
|---|---|
| `lib.rs` | A Nielsen PRIV frame is found in MPEG-TS (with its PTS) and in packed audio; other owners are not. `to_json` escapes quotes. A binary payload shows as hexadecimal. |
| `id3.rs` | A built PRIV tag reads back. Two tags at the head of a segment are both found. A bad tag gives no frames. v2.3 frame sizes read as plain integers. |
| `transport_stream.rs` | The demux finds the ID3 tag and its PTS in a small transport stream. |
| `hls.rs` | Relative, absolute-path, scheme-relative and absolute URIs join correctly. Variants come lowest bandwidth first. A media playlist gives its sequence, target duration and segments. |
| `pcm.rs` | Planar audio goes to the backend interleaved, and a detection comes out after 1 s (a stand-in backend). With no library, the decoder is not active and gives a reason. |

These tests need no licensed decoder and no network.

The Tap's crate `wbs-watermark-app` (apps/watermark) has its own tests: run `cargo test -p wbs-watermark-app` in
[Ward-Beck-Audio-Tap](https://github.com/WardBeckSystems/Ward-Beck-Audio-Tap).

## Test by hand

1. Build and load the plugin: `python3 tools/build_plugins.py WATERMARK` in a WBSps.ca checkout. It loads the plugin
   in REAPER.
2. With no licensed library installed, make sure that the panel shows **NO DECODER** and the reason, and that the
   NIELSEN lamp is off.
3. Make sure that the audio of the track passes with no change, with LISTEN in and out.
4. In the Tap, send `POST /api/watermark {"hls": "<playlist URL>"}` with an HLS stream that carries Nielsen ID3 tags.
   Make sure that `GET /api/watermark` shows the watch, its status (`ID3 · <n> segments read · <n> found`) and the
   detections.
5. Send `POST /api/watermark {"stop": "hls:<playlist URL>"}`. Make sure that the watch is gone.

Last test by hand: no test by hand is recorded yet.
