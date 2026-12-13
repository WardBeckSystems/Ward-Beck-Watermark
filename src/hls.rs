// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! HLS playlists: which playlist to follow and which segments are new. This file has no network code: the caller
//! reads the URLs (the Tap uses its HTTP client).
//!
//! Why a separate file: the playlist parse is one job. The HLS watch of the Tap uses `variants` and `media`.

/// A media playlist: its first sequence number, its target duration in seconds, its segments in order (absolute
/// URLs), and if it has ended. Why: the HLS watch reads each new segment one time.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Media {
    pub sequence: u64,
    pub target_s: f64,
    pub segments: Vec<String>,
    pub ended: bool,
}

/// Gives `uri` as an absolute URL, relative to the playlist at `base`. Why: playlists often give relative URIs.
pub fn join(base: &str, uri: &str) -> String {
    if uri.contains("://") {
        return uri.to_string();
    }
    let base = base.split(['?', '#']).next().unwrap_or(base);
    if let Some(rest) = uri.strip_prefix('/') {
        if uri.starts_with("//") {
            let scheme = base.split("://").next().unwrap_or("https");
            return format!("{scheme}:{uri}");
        }
        let origin_end = base.find("://").map(|i| i + 3).and_then(|s| base[s..].find('/').map(|j| s + j)).unwrap_or(base.len());
        return format!("{}/{}", &base[..origin_end], rest);
    }
    match base.rfind('/') {
        Some(i) => format!("{}{}", &base[..=i], uri),
        None => uri.to_string(),
    }
}

/// Gives the variants of a master playlist (absolute URLs), lowest bandwidth first. Empty for a media playlist.
/// Why: the HLS watch follows the variant with the lowest bandwidth.
pub fn variants(base: &str, text: &str) -> Vec<String> {
    let mut out: Vec<(u64, String)> = Vec::new();
    let mut bw: Option<u64> = None;
    for line in text.lines().map(str::trim) {
        if let Some(attrs) = line.strip_prefix("#EXT-X-STREAM-INF:") {
            bw = attrs
                .split(',')
                .find_map(|a| a.trim().strip_prefix("BANDWIDTH="))
                .and_then(|v| v.parse().ok())
                .or(Some(u64::MAX));
        } else if !line.is_empty() && !line.starts_with('#') {
            if let Some(b) = bw.take() {
                out.push((b, join(base, line)));
            }
        }
    }
    out.sort_by_key(|(b, _)| *b);
    out.into_iter().map(|(_, u)| u).collect()
}

/// Reads a media playlist. The default target duration is 6 s. Why: the HLS watch finds the new segments in it.
pub fn media(base: &str, text: &str) -> Media {
    let mut m = Media { target_s: 6.0, ..Default::default() };
    for line in text.lines().map(str::trim) {
        if let Some(v) = line.strip_prefix("#EXT-X-MEDIA-SEQUENCE:") {
            m.sequence = v.trim().parse().unwrap_or(0);
        } else if let Some(v) = line.strip_prefix("#EXT-X-TARGETDURATION:") {
            m.target_s = v.trim().parse().unwrap_or(6.0);
        } else if line.starts_with("#EXT-X-ENDLIST") {
            m.ended = true;
        } else if !line.is_empty() && !line.starts_with('#') {
            m.segments.push(join(base, line));
        }
    }
    m
}

/// The unit tests of the playlist parse.
#[cfg(test)]
mod tests {
    use super::*;

    /// Checks relative, absolute-path, scheme-relative and absolute URIs.
    #[test]
    fn joins() {
        let b = "https://cdn.example/live/x/index.m3u8?tok=1";
        assert_eq!(join(b, "seg1.ts"), "https://cdn.example/live/x/seg1.ts");
        assert_eq!(join(b, "/a/seg1.ts"), "https://cdn.example/a/seg1.ts");
        assert_eq!(join(b, "//other/s.ts"), "https://other/s.ts");
        assert_eq!(join(b, "http://o/s.ts"), "http://o/s.ts");
    }

    /// Checks the order of the variants and the parse of a media playlist.
    #[test]
    fn master_then_media() {
        let master = "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=900000\nhi.m3u8\n#EXT-X-STREAM-INF:BANDWIDTH=200000,CODECS=\"mp4a\"\nlo.m3u8\n";
        assert_eq!(variants("http://h/m.m3u8", master), vec!["http://h/lo.m3u8", "http://h/hi.m3u8"]);
        let pl = "#EXTM3U\n#EXT-X-TARGETDURATION:4\n#EXT-X-MEDIA-SEQUENCE:17\n#EXTINF:4,\na.ts\n#EXTINF:4,\nb.ts\n";
        let m = media("http://h/lo.m3u8", pl);
        assert_eq!((m.sequence, m.target_s, m.segments.len(), m.ended), (17, 4.0, 2, false));
        assert!(variants("http://h/lo.m3u8", pl).is_empty());
    }
}
