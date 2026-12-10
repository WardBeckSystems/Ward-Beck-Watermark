// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! Ward-Beck Watermark: finds the Nielsen watermark in a stream.
//!
//! Two decoders, one result (`Detection`):
//!
//! - **ID3** (`id3`, `ts`, `hls`): the Nielsen ID3 tags (PRIV frames owned by `www.nielsen.com`) an
//!   encoder or transcoder writes into HLS, in MPEG-TS timed metadata or at the head of a packed
//!   audio segment. These are what Nielsen's app SDKs read. Built in.
//! - **PCM** (`pcm`): the watermark in the audio itself (NAES II / CBET). Its decoder is licensed by
//!   Nielsen and is not built in: a licensee's library plugs in through
//!   `include/wbs_watermark_decoder.h`. Without one, PCM streams say "library not installed".
//!
//! The payloads are shown as they come; nothing here interprets Nielsen's codes.

pub mod hls;
pub mod id3;
pub mod pcm;
pub mod ts;

pub use pcm::PcmDecoder;

/// The owner of a Nielsen ID3 PRIV frame.
pub const NIELSEN_OWNER: &str = "www.nielsen.com";

/// One watermark found.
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
    /// ID3: the tag's PTS in seconds; PCM: seconds into the stream.
    pub offset_s: Option<f64>,
    pub confidence: Option<f32>,
    /// When it was found (Unix ms).
    pub at_ms: u64,
}

impl Detection {
    /// As JSON (no serde here: the Tap and the plugin both just want the text).
    pub fn to_json(&self) -> String {
        fn s(v: &str) -> String {
            let mut o = String::with_capacity(v.len() + 2);
            o.push('"');
            for c in v.chars() {
                match c {
                    '"' => o.push_str("\\\""),
                    '\\' => o.push_str("\\\\"),
                    c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
                    c => o.push(c),
                }
            }
            o.push('"');
            o
        }
        let num = |v: Option<f64>| v.filter(|x| x.is_finite()).map(|x| format!("{x}")).unwrap_or_else(|| "null".into());
        format!(
            "{{\"kind\":{},\"system\":{},\"code\":{},\"fields\":[{}],\"offset_s\":{},\"confidence\":{},\"at_ms\":{}}}",
            s(&self.kind),
            s(&self.system),
            s(&self.code),
            self.fields.iter().map(|f| s(f)).collect::<Vec<_>>().join(","),
            num(self.offset_s),
            num(self.confidence.map(f64::from)),
            self.at_ms
        )
    }
}

/// A payload split on '/', empty parts dropped.
pub fn split_fields(code: &str) -> Vec<String> {
    code.split('/').filter(|p| !p.is_empty()).map(str::to_string).collect()
}

fn printable(data: &[u8]) -> String {
    let t = data.strip_suffix(&[0]).unwrap_or(data);
    if t.iter().all(|&b| (0x20..0x7f).contains(&b)) {
        String::from_utf8_lossy(t).into_owned()
    } else {
        t.iter().map(|b| format!("{b:02x}")).collect()
    }
}

/// Nielsen detections in one ID3 tag (`pts` in 90 kHz ticks, if the tag had one).
pub fn nielsen_in_tag(tag: &[u8], pts: Option<u64>, now_ms: u64) -> Vec<Detection> {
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
                offset_s: pts.map(|p| p as f64 / 90_000.0),
                confidence: None,
                at_ms: now_ms,
            }
        })
        .collect()
}

/// Nielsen detections in one HLS segment (MPEG-TS, or packed audio with leading ID3 tags).
pub fn nielsen_in_segment(data: &[u8], now_ms: u64) -> Vec<Detection> {
    if ts::is_ts(data) {
        ts::id3_tags(data).iter().flat_map(|t| nielsen_in_tag(&t.tag, t.pts, now_ms)).collect()
    } else {
        id3::leading_tags(data).iter().flat_map(|t| nielsen_in_tag(t, None, now_ms)).collect()
    }
}

/// Unix time in ms.
pub fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

#[cfg(feature = "vst")]
mod editor;
#[cfg(feature = "vst")]
mod plugin;
#[cfg(feature = "vst")]
pub use plugin::*;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nielsen_priv_in_ts_and_in_packed_audio() {
        let tag = id3::build_priv_tag(NIELSEN_OWNER, b"/one/two//three");
        let other = id3::build_priv_tag("com.apple.streaming.transportStreamTimestamp", &[0, 0, 0, 0, 0, 1, 0x5f, 0x90]);

        let ts = ts::tests::ts_with_tag(&tag, 90_000 * 10);
        let d = nielsen_in_segment(&ts, 5);
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].code, "/one/two//three");
        assert_eq!(d[0].fields, vec!["one", "two", "three"]);
        assert_eq!(d[0].offset_s, Some(10.0));

        let mut aac = other.clone();
        aac.extend(&tag);
        aac.extend([0xff, 0xf1]);
        let d = nielsen_in_segment(&aac, 5);
        assert_eq!((d.len(), d[0].offset_s), (1, None));
        assert!(nielsen_in_segment(&other, 5).is_empty());
    }

    #[test]
    fn json_escapes() {
        let d = Detection {
            kind: "id3".into(),
            system: "NIELSEN-ID3".into(),
            code: "a\"b".into(),
            fields: vec!["a\"b".into()],
            offset_s: None,
            confidence: Some(0.5),
            at_ms: 7,
        };
        assert_eq!(
            d.to_json(),
            r#"{"kind":"id3","system":"NIELSEN-ID3","code":"a\"b","fields":["a\"b"],"offset_s":null,"confidence":0.5,"at_ms":7}"#
        );
    }

    #[test]
    fn binary_payload_shows_as_hex() {
        assert_eq!(printable(&[1, 2, 0xff]), "0102ff");
        assert_eq!(printable(b"abc\0"), "abc");
    }
}
