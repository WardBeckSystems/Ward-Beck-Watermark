# WBS Watermark — plugin manual

Ward-Beck Watermark finds audience-measurement watermarks: the codes a ratings system hides in broadcast audio, and the
ID3 tags an encoder writes into HLS streams. It is a Ward-Beck monitoring tool, not a copy of an older module. This
crate (`wbs-watermark`) is two things: the decoders for the Ward-Beck Audio Tap, and a VST3 / CLAP plugin (and
standalone app) that listens to the track it sits on. The audio passes through untouched. Reading the watermark in the
audio needs the licensed decoder library, which is not included (see [The decoder slot](#the-decoder-slot)).

## Install

Free. No key, no activation.

| OS | VST3 | CLAP |
|---|---|---|
| Linux | `~/.vst3/wbs-watermark.vst3` | `~/.clap/wbs-watermark.clap` |
| Windows | `C:\Program Files\Common Files\VST3\` | `C:\Program Files\Common Files\CLAP\` |
| macOS | `/Library/Audio/Plug-Ins/VST3/` or `~/Library/Audio/Plug-Ins/VST3/` | `/Library/Audio/Plug-Ins/CLAP/` or `~/Library/Audio/Plug-Ins/CLAP/` |

Build from this folder:

```bash
cargo test --no-default-features                 # the decoders' tests
cargo xtask bundle wbs-watermark --release       # target/bundled/wbs-watermark.vst3 and .clap
cargo run --release --features standalone --bin wbs-watermark-standalone -- --backend dummy
```

The standalone `wbs-watermark-standalone` shows the panel without a DAW. `--backend auto` (the default) uses JACK when
it is there and falls back to `dummy` (no audio in or out). On Linux `--backend alsa --input-device <name>` listens to
an ALSA input; `--sample-rate` and `--period-size` (default 48000 / 512) apply to every backend but JACK. `--help`
lists the rest. In a WBSps.ca checkout, `python3 tools/build_plugins.py WATERMARK` builds, tests, deploys into
`~/.vst3` / `~/.clap` and loads it in REAPER.

### The decoder slot

The licensed audio decoder is a small library with the five C functions of
[`include/wbs_watermark_decoder.h`](include/wbs_watermark_decoder.h) (`wbs_wm_abi` must return 1). The plugin and
the Tap look for it in this order, first found wins:

1. the path in `WBS_WATERMARK_DECODER`
2. Linux `~/.local/lib/ward-beck/libwbs_watermark_decoder.so`, macOS
   `~/Library/Application Support/Ward-Beck/libwbs_watermark_decoder.dylib`, Windows
   `%APPDATA%\Ward-Beck\wbs_watermark_decoder.dll`
3. beside the program's own binary (the host, the standalone or the Tap)

## The panel

![Watermark panel at default settings, numbered](manual/panel.png)

The panel stands upright as in the console: WBS and WM at the top, LISTEN near the foot. The WBS logo bottom right
opens ward-beck.ca. The picture was taken with no decoder installed and no input, so no codes show.

## Controls

| # | Control | Range | Default | What it does |
|---|---|---|---|---|
| 1 | NIELSEN (green lamp) | — | off | Lights for 15 s after the newest code found. Stays dark without a decoder. |
| 2 | Decoder status (readout) | — | NO DECODER | The loaded decoder's name (up to two lines). Without one: NO DECODER and, under it, why: LIBRARY NOT INSTALLED, the library that would not load and its error, or the channels and rate it cannot take. |
| — | Codes found (readout, not in the picture) | — | — | When a code is found, the panel lists the newest one below the status: its system name, then the payload split on `/` into one field per line (18 characters a line), shown as it came, not interpreted. `N FOUND` at the foot counts the codes kept (the last 32). |
| 3 | LISTEN (white push) | in / out | in | In: a copy of the track goes to the decoder. Out: the decoder rests. The audio passes untouched either way. |

## Signal flow

```mermaid
flowchart LR
  IN[track in] --> OUT[track out, untouched]
  IN -- "LISTEN in and a decoder loaded" --> Q[queue, 256 blocks] --> T[decoder thread] --> DEC[licensed decoder]
  DEC --> F[codes found, last 32] --> P[panel: NIELSEN lamp, system, fields, N FOUND]
```

The decoder never runs on the audio thread. A full queue drops a block rather than stall the audio.

## Operating tips

- Push-buttons latch: click toggles; pressed in = on, the cap sits lower and darker.
- Put it on the track or bus that carries the program as aired. The decoder reads the audio as the host plays it, so
  processing before it (heavy EQ, data reduction) can hide codes.
- Turn LISTEN out on instances you are not watching: it saves the decoder's CPU without touching the audio.
- The plugin reads audio only. To read the ID3 tags in an HLS stream, use the Audio Tap (below).

## In the Ward-Beck Audio Tap

The Tap's `apps/watermark` uses this crate without the plugin (`default-features = false`). A *watch* is one input:

- `POST /api/watermark {"flow": "<flow id>"}`: an MXL or receiver flow, read every 100 ms into the audio decoder;
- `POST /api/watermark {"hls": "<playlist URL>"}`: an HLS stream, each new segment read for the ID3 tags (MPEG-TS timed
  metadata or the head of a packed-audio segment). This needs no licensed library;
- `POST /api/watermark {"stop": "<watch id>"}`: ends a watch;
- `GET /api/watermark` (`?since=<ms>`): the decoder, every watch and what it found (the last 500).

In the XTM, the data tab's NIELSEN box picks what to watch and the codes found show as markers on the loudness scope.

## Specifications

| | |
|---|---|
| Latency | 0 samples (audio passes untouched) |
| Sample rates | any the host runs; the decoder is opened at the host's rate and may refuse some |
| Channels | stereo in / out, or mono in / out |
| Parameters | 1 (LISTEN) |
| Formats | VST3, CLAP, standalone; decoder library through a C ABI (`WBS_WM_ABI 1`) |
| IDs | CLAP `ca.ward-beck.watermark`; VST3 class `WBS-Watermark-01` |
| Version | 0.1.0 |

## Troubleshooting

- **NO DECODER:** the licensed library is not in any of the places above, has a different ABI, or cannot take the
  track's channel count or sample rate. The panel does not say which; check the file name and path, and try 48 kHz
  stereo.
- **Installed the decoder but still NO DECODER:** the library is looked for once per program run. Restart the host (or
  the standalone).
- **The lamp never lights:** LISTEN is out, there is no decoder, or the program carries no code. The lamp goes dark 15 s
  after the last code found.
- **The host does not list it:** check the bundle is in the VST3 / CLAP folder above, then rescan plugins.
- **Linux standalone hears nothing:** with no JACK server, `auto` falls back to `dummy`. Start JACK, or run with
  `--backend alsa --input-device <name>` (an empty name lists the devices).

Anthony Peter Kuzub — Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca). Licensed under the Apache License 2.0; maintainer: i@like.audio
