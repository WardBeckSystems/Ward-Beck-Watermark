/* Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
 *
 * The decoder slot of the Ward-Beck Watermark (the Tap's watermark app and the VST3 / CLAP plugin).
 *
 * Nielsen's audio watermark decoder (NAES II / CBET) is licensed by Nielsen and is not part of
 * this repository. A licensee builds a small shared library around it that exports these five
 * functions, and points the Tap and the plugin at it:
 *
 *   WBS_WATERMARK_DECODER=/path/to/libwbs_watermark_decoder.so   (.dylib on macOS, .dll on Windows)
 *
 * or drops it in the Ward-Beck folder (Linux ~/.local/lib/ward-beck/, macOS
 * ~/Library/Application Support/Ward-Beck/, Windows %APPDATA%\Ward-Beck\), or beside the Tap's binary.
 * Without it the PCM decoder reports "no decoder" and only Nielsen ID3 tags in HLS are read.
 */
#ifndef WBS_WATERMARK_DECODER_H
#define WBS_WATERMARK_DECODER_H

#include <stdint.h>

#define WBS_WM_ABI 1

typedef struct {
    char system[16];   /* "NAES2", "CBET", ... (NUL-terminated) */
    char code[128];    /* the decoded code as the decoder prints it: SID, timestamp ... (NUL-terminated) */
    double offset_s;   /* where in the audio pushed so far it was found (seconds from open) */
    float confidence;  /* 0..1, or < 0 when the decoder gives none */
} wbs_wm_detection;

/* WBS_WM_ABI. */
uint32_t wbs_wm_abi(void);
/* The decoder's name and version, for the status line (static string). */
const char *wbs_wm_name(void);
/* One decoder per stream. NULL if it cannot take this rate / channel count. */
void *wbs_wm_open(uint32_t sample_rate, uint32_t channels);
/* Feed interleaved float frames (-1..1). Writes up to max_out detections, returns how many (< 0 = error). */
int32_t wbs_wm_push(void *h, const float *interleaved, uint32_t frames, wbs_wm_detection *out, int32_t max_out);
void wbs_wm_close(void *h);

#endif
