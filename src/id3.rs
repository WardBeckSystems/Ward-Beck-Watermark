// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (1@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! ID3v2 tags (v2.3 and v2.4), as HLS carries them: timed metadata in MPEG-TS, or at the head
//! of a packed-audio segment. Only what a watermark reader needs: the frames and their bytes.

/// One ID3 frame: its four-letter id and its body.
#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    pub id: String,
    pub body: Vec<u8>,
}

fn synchsafe(b: &[u8]) -> usize {
    b.iter().take(4).fold(0usize, |a, &x| (a << 7) | (x & 0x7f) as usize)
}

fn be32(b: &[u8]) -> usize {
    b.iter().take(4).fold(0usize, |a, &x| (a << 8) | x as usize)
}

/// The length of the ID3v2 tag at the start of `data` (header included), if one starts there.
pub fn tag_len(data: &[u8]) -> Option<usize> {
    if data.len() < 10 || &data[..3] != b"ID3" || data[3] == 0xff || data[4] == 0xff {
        return None;
    }
    if data[6..10].iter().any(|&b| b & 0x80 != 0) {
        return None;
    }
    let footer = if data[3] >= 4 && data[5] & 0x10 != 0 { 10 } else { 0 };
    Some(10 + synchsafe(&data[6..10]) + footer)
}

/// The frames of the ID3v2 tag at the start of `data` (none if there is no tag, or it is cut short).
pub fn frames(data: &[u8]) -> Vec<Frame> {
    let mut out = Vec::new();
    let Some(len) = tag_len(data) else { return out };
    let major = data[3];
    let flags = data[5];
    let end = len.min(data.len());
    let mut i = 10;
    if flags & 0x40 != 0 && i + 4 <= end {
        // extended header: v2.4 counts itself (synchsafe), v2.3 does not
        i += if major >= 4 { synchsafe(&data[i..i + 4]) } else { 4 + be32(&data[i..i + 4]) };
    }
    while i + 10 <= end {
        let id = &data[i..i + 4];
        if id[0] == 0 || !id.iter().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()) {
            break; // padding
        }
        let size = if major >= 4 { synchsafe(&data[i + 4..i + 8]) } else { be32(&data[i + 4..i + 8]) };
        let start = i + 10;
        if start + size > end {
            break;
        }
        out.push(Frame { id: String::from_utf8_lossy(id).into_owned(), body: data[start..start + size].to_vec() });
        i = start + size;
    }
    out
}

/// Every ID3v2 tag laid end to end at the start of `data` (a packed-audio segment may carry several).
pub fn leading_tags(data: &[u8]) -> Vec<&[u8]> {
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(n) = tag_len(&data[i..]) {
        let end = (i + n).min(data.len());
        out.push(&data[i..end]);
        i = end;
    }
    out
}

/// A PRIV frame's owner and data.
pub fn priv_frame(f: &Frame) -> Option<(String, Vec<u8>)> {
    if f.id != "PRIV" {
        return None;
    }
    let nul = f.body.iter().position(|&b| b == 0)?;
    Some((String::from_utf8_lossy(&f.body[..nul]).into_owned(), f.body[nul + 1..].to_vec()))
}

/// Build an ID3v2.4 tag holding one PRIV frame (tests and the plugin's self-check).
pub fn build_priv_tag(owner: &str, data: &[u8]) -> Vec<u8> {
    fn ss(n: usize) -> [u8; 4] {
        [((n >> 21) & 0x7f) as u8, ((n >> 14) & 0x7f) as u8, ((n >> 7) & 0x7f) as u8, (n & 0x7f) as u8]
    }
    let mut body = owner.as_bytes().to_vec();
    body.push(0);
    body.extend_from_slice(data);
    let mut frame = b"PRIV".to_vec();
    frame.extend_from_slice(&ss(body.len()));
    frame.extend_from_slice(&[0, 0]);
    frame.extend_from_slice(&body);
    let mut tag = b"ID3\x04\x00\x00".to_vec();
    tag.extend_from_slice(&ss(frame.len()));
    tag.extend_from_slice(&frame);
    tag
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_its_own_priv_tag() {
        let tag = build_priv_tag("www.nielsen.com", b"/a/b/c");
        assert_eq!(tag_len(&tag), Some(tag.len()));
        let f = frames(&tag);
        assert_eq!(f.len(), 1);
        assert_eq!(priv_frame(&f[0]), Some(("www.nielsen.com".into(), b"/a/b/c".to_vec())));
    }

    #[test]
    fn several_tags_back_to_back_then_audio() {
        let mut seg = build_priv_tag("com.apple.streaming.transportStreamTimestamp", &[0; 8]);
        seg.extend(build_priv_tag("www.nielsen.com", b"x"));
        seg.extend_from_slice(&[0xff, 0xf1, 0x50, 0x80]); // ADTS
        assert_eq!(leading_tags(&seg).len(), 2);
    }

    #[test]
    fn not_a_tag() {
        assert!(frames(b"ID3\x04\x00\x00\x80\x00\x00\x00").is_empty());
        assert!(frames(b"hello").is_empty());
    }

    #[test]
    fn v23_sizes_are_plain() {
        // v2.3: frame size is a plain big-endian integer
        let mut t = b"ID3\x03\x00\x00\x00\x00\x00\x13PRIV\x00\x00\x00\x09\x00\x00ab\x00xyzw\x00\x00".to_vec();
        t.truncate(10 + 0x13);
        let f = frames(&t);
        assert_eq!(priv_frame(&f[0]).unwrap().0, "ab");
    }
}
