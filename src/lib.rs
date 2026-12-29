// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! Ward-Beck Watermark: finds the Nielsen watermark in a stream.
//!
//! Two decoders give one result (`Detection`):
//!
//! - **ID3 (IDentify an MP3: the tag format)** (`id3`, `transport_stream`, `hls`): the Nielsen ID3 tags (PRIV frames
//!   owned by `www.nielsen.com`). An encoder or a transcoder writes them into HLS (HTTP (HyperText Transfer Protocol)
//!   Live Streaming), in MPEG-TS (Moving Picture Experts Group Transport Stream) timed metadata or at the head of a
//!   packed-audio segment. Nielsen's app SDKs (Software Development Kits) read these tags. This decoder is built in.
//! - **PCM (Pulse-Code Modulation)** (`pcm`): the watermark in the audio itself (NAES II (Nielsen Audio Encoding
//!   System II) / CBET (Critical Band Encoding Technology)). Nielsen licenses its decoder, so it is not built in. A
//!   licensee's library plugs in through `include/wbs_watermark_decoder.h`. Without one, PCM streams say "library not
//!   installed".
//!
//! The payloads show as they come. Nothing here interprets Nielsen's codes.
//!
//! User request: a watermark reader for the Tap (any flow, any HLS stream) and as a VST3 (Virtual Studio Technology
//! version 3) / CLAP (CLever Audio Plug-in) plugin on any track.
//!
//! Files: lib.rs (the result and the ID3 entry points), id3.rs, transport_stream.rs, hls.rs, pcm.rs, plugin.rs,
//! editor.rs.

pub mod hls;
pub mod id3;
pub mod pcm;
pub mod transport_stream;

pub use pcm::PcmDecoder;

/// The owner of a Nielsen ID3 PRIV frame. Why: `nielsen_in_tag` keeps only the PRIV frames of this owner.
pub const NIELSEN_OWNER: &str = "www.nielsen.com";

/// One watermark found. Why: both decoders give this one result, so that the Tap and the plugin show one shape.
#[derive(Clone, Debug, PartialEq)]
pub struct Detection {
    /// "id3" (an ID3 tag in a stream) or "pcm" (the licensed audio decoder).
    pub kind: String,
    /// "NIELSEN-ID3", or what the PCM decoder calls it (NAES2, CBET ...).
    pub system: String,
    /// The payload as text, exactly as it came.
    pub code: String,
    /// The payload split on '/' (empty parts dropped), for display.
    pub fields: Vec<String>,
    /// ID3: the tag's presentation time stamp in seconds; PCM: seconds into the stream. Written as "offset_s" in the
    /// JSON (JavaScript Object Notation).
    pub offset_seconds: Option<f64>,
    /// The confidence from the PCM decoder, 0 … 1. `None` for ID3 and when the decoder gives none.
    pub confidence: Option<f32>,
    /// When it was found (Unix time in milliseconds). Why the short name: the Tap reads this field.
    pub at_milliseconds: u64,
}

impl Detection {
    /// Writes the detection as JSON. Why: the Tap gives it in GET /api/watermark. The crate has no serde, because the
    /// Tap and the plugin need only the text.
    pub fn to_json(&self) -> String {
        /// Writes a JSON string with escapes. Why: a code can hold quotes and control characters.
        fn json_string(text: &str) -> String {
            let mut output = String::with_capacity(text.len() + 2);
            output.push('"');
            for character in text.chars() {
                match character {
                    '"' => output.push_str("\\\""),
                    '\\' => output.push_str("\\\\"),
                    control if (control as u32) < 0x20 => output.push_str(&format!("\\u{:04x}", control as u32)),
                    other => output.push(other),
                }
            }
            output.push('"');
            output
        }
        let number_or_null = |value: Option<f64>| {
            value.filter(|number| number.is_finite()).map(|number| format!("{number}")).unwrap_or_else(|| "null".into())
        };
        format!(
            "{{\"kind\":{},\"system\":{},\"code\":{},\"fields\":[{}],\"offset_s\":{},\"confidence\":{},\"at_ms\":{}}}",
            json_string(&self.kind),
            json_string(&self.system),
            json_string(&self.code),
            self.fields.iter().map(|field| json_string(field)).collect::<Vec<_>>().join(","),
            number_or_null(self.offset_seconds),
            number_or_null(self.confidence.map(f64::from)),
            self.at_milliseconds
        )
    }
}

/// Splits a payload on '/' and drops the empty parts. Why: the panel and the Tap show the code field by field.
pub fn split_fields(code: &str) -> Vec<String> {
    code.split('/').filter(|part| !part.is_empty()).map(str::to_string).collect()
}

/// Gives a payload as text when it is printable ASCII (American Standard Code for Information Interchange), without a
/// last zero byte, else as hexadecimal.
/// Why: a binary payload must show without damage to the display.
fn printable(data: &[u8]) -> String {
    let trimmed = data.strip_suffix(&[0]).unwrap_or(data);
    if trimmed.iter().all(|&byte| (0x20..0x7f).contains(&byte)) {
        String::from_utf8_lossy(trimmed).into_owned()
    } else {
        trimmed.iter().map(|byte| format!("{byte:02x}")).collect()
    }
}

/// Gives the Nielsen detections in one ID3 tag. `presentation_timestamp` is in 90 kilohertz ticks, when the tag had one.
/// Why: `nielsen_in_segment` calls it for each tag; the Tap tests call it directly.
pub fn nielsen_in_tag(tag: &[u8], presentation_timestamp: Option<u64>, now_milliseconds: u64) -> Vec<Detection> {
    id3::frames(tag)
        .iter()
        .filter_map(id3::priv_frame)
        .filter(|(owner, _)| owner.eq_ignore_ascii_case(NIELSEN_OWNER))
        .map(|(_, data)| {
            let code = printable(&data);
            Detection {
                kind: "id3".into(),
                system: "NIELSEN-ID3".into(),
                fields: split_fields(&code),
                code,
                offset_seconds: presentation_timestamp.map(|ticks| ticks as f64 / 90_000.0),
                confidence: None,
                at_milliseconds: now_milliseconds,
            }
        })
        .collect()
}

/// Gives the Nielsen detections in one HLS segment (MPEG-TS, or packed audio with ID3 tags at its head).
/// Why: the HLS watch of the Tap calls it for each new segment.
pub fn nielsen_in_segment(data: &[u8], now_milliseconds: u64) -> Vec<Detection> {
    if transport_stream::is_transport_stream(data) {
        transport_stream::id3_tags(data)
            .iter()
            .flat_map(|timed_tag| nielsen_in_tag(&timed_tag.tag, timed_tag.presentation_timestamp, now_milliseconds))
            .collect()
    } else {
        id3::leading_tags(data).iter().flat_map(|tag| nielsen_in_tag(tag, None, now_milliseconds)).collect()
    }
}

/// Gives the Unix time in milliseconds. Why: each detection carries the time when it was found. Why the short name: the
/// Tap calls it.
pub fn now_milliseconds() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|duration| duration.as_millis() as u64).unwrap_or(0)
}

#[cfg(feature = "vst")]
mod editor;
#[cfg(feature = "vst")]
mod plugin;
#[cfg(feature = "vst")]
pub use plugin::*;

/// The unit tests of the ID3 entry points and the JSON.
#[cfg(test)]
mod tests {
    use super::*;

    /// Checks that a Nielsen PRIV frame is found in MPEG-TS (with its presentation time stamp) and in packed audio, and
    /// no other owner.
    #[test]
    fn nielsen_priv_in_transport_stream_and_in_packed_audio() {
        let tag = id3::build_priv_tag(NIELSEN_OWNER, b"/one/two//three");
        let other = id3::build_priv_tag("com.apple.streaming.transportStreamTimestamp", &[0, 0, 0, 0, 0, 1, 0x5f, 0x90]);

        let stream = transport_stream::tests::transport_stream_with_tag(&tag, 90_000 * 10);
        let detections = nielsen_in_segment(&stream, 5);
        assert_eq!(detections.len(), 1);
        assert_eq!(detections[0].code, "/one/two//three");
        assert_eq!(detections[0].fields, vec!["one", "two", "three"]);
        assert_eq!(detections[0].offset_seconds, Some(10.0));

        let mut packed_audio = other.clone();
        packed_audio.extend(&tag);
        packed_audio.extend([0xff, 0xf1]);
        let detections = nielsen_in_segment(&packed_audio, 5);
        assert_eq!((detections.len(), detections[0].offset_seconds), (1, None));
        assert!(nielsen_in_segment(&other, 5).is_empty());
    }

    /// Checks that `to_json` escapes quotes.
    #[test]
    fn json_escapes() {
        let detection = Detection {
            kind: "id3".into(),
            system: "NIELSEN-ID3".into(),
            code: "a\"b".into(),
            fields: vec!["a\"b".into()],
            offset_seconds: None,
            confidence: Some(0.5),
            at_milliseconds: 7,
        };
        assert_eq!(
            detection.to_json(),
            r#"{"kind":"id3","system":"NIELSEN-ID3","code":"a\"b","fields":["a\"b"],"offset_s":null,"confidence":0.5,"at_ms":7}"#
        );
    }

    /// Checks that a binary payload shows as hexadecimal and that a last zero byte is removed.
    #[test]
    fn binary_payload_shows_as_hexadecimal() {
        assert_eq!(printable(&[1, 2, 0xff]), "0102ff");
        assert_eq!(printable(b"abc\0"), "abc");
    }
}
