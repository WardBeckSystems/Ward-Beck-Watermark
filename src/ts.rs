// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! MPEG-TS timed metadata: the ID3 tags an HLS segment carries in its metadata PES
//! (PMT stream_type 0x15), each with its PTS.

const PKT: usize = 188;

/// One ID3 tag out of a transport stream, and its presentation time (90 kHz), if it had one.
#[derive(Clone, Debug, PartialEq)]
pub struct TimedTag {
    pub pts: Option<u64>,
    pub tag: Vec<u8>,
}

fn payload(p: &[u8]) -> Option<&[u8]> {
    let afc = (p[3] >> 4) & 3;
    match afc {
        1 => Some(&p[4..]),
        3 => {
            let skip = 5 + p[4] as usize;
            (skip <= PKT).then(|| &p[skip..])
        }
        _ => None,
    }
}

/// The PIDs of a PSI section (PAT / PMT) payload, skipping the pointer field.
fn section(pl: &[u8]) -> Option<&[u8]> {
    let ptr = *pl.first()? as usize;
    let s = pl.get(1 + ptr..)?;
    if s.len() < 3 {
        return None;
    }
    let len = (((s[1] & 0x0f) as usize) << 8) | s[2] as usize;
    s.get(..(3 + len).min(s.len()))
}

fn pts_of(pes: &[u8]) -> Option<u64> {
    if pes.len() < 14 || pes[7] & 0x80 == 0 {
        return None;
    }
    let b = &pes[9..14];
    Some(
        (((b[0] >> 1) & 0x07) as u64) << 30
            | (b[1] as u64) << 22
            | ((b[2] >> 1) as u64) << 15
            | (b[3] as u64) << 7
            | (b[4] >> 1) as u64,
    )
}

fn finish(pes: &[u8], out: &mut Vec<TimedTag>) {
    if pes.len() < 9 || pes[..3] != [0, 0, 1] {
        return;
    }
    let body = &pes[(9 + pes[8] as usize).min(pes.len())..];
    for t in crate::id3::leading_tags(body) {
        out.push(TimedTag { pts: pts_of(pes), tag: t.to_vec() });
    }
}

/// Is this a transport stream (sync bytes every 188)?
pub fn is_ts(data: &[u8]) -> bool {
    data.len() >= PKT && data[0] == 0x47 && (data.len() < 2 * PKT || data[PKT] == 0x47)
}

/// Every ID3 tag in the metadata streams of a transport stream.
pub fn id3_tags(data: &[u8]) -> Vec<TimedTag> {
    let mut pmt_pids: Vec<u16> = Vec::new();
    let mut id3_pids: Vec<u16> = Vec::new();
    let mut pes: std::collections::HashMap<u16, Vec<u8>> = Default::default();
    let mut out = Vec::new();
    for p in data.chunks_exact(PKT) {
        if p[0] != 0x47 {
            continue;
        }
        let pusi = p[1] & 0x40 != 0;
        let pid = (((p[1] & 0x1f) as u16) << 8) | p[2] as u16;
        let Some(pl) = payload(p) else { continue };
        if pid == 0 && pusi {
            if let Some(s) = section(pl) {
                // PAT: program loops after the 8-byte header, CRC last
                let loops = s.get(8..s.len().saturating_sub(4)).unwrap_or(&[]);
                for e in loops.chunks_exact(4) {
                    let prog = ((e[0] as u16) << 8) | e[1] as u16;
                    let ppid = (((e[2] & 0x1f) as u16) << 8) | e[3] as u16;
                    if prog != 0 && !pmt_pids.contains(&ppid) {
                        pmt_pids.push(ppid);
                    }
                }
            }
        } else if pmt_pids.contains(&pid) && pusi {
            if let Some(s) = section(pl) {
                if s.len() < 16 {
                    continue;
                }
                let info = (((s[10] & 0x0f) as usize) << 8) | s[11] as usize;
                let mut i = 12 + info;
                let end = s.len().saturating_sub(4);
                while i + 5 <= end {
                    let st = s[i];
                    let epid = (((s[i + 1] & 0x1f) as u16) << 8) | s[i + 2] as u16;
                    let es = (((s[i + 3] & 0x0f) as usize) << 8) | s[i + 4] as usize;
                    if st == 0x15 && !id3_pids.contains(&epid) {
                        id3_pids.push(epid);
                    }
                    i += 5 + es;
                }
            }
        } else if id3_pids.contains(&pid) {
            let buf = pes.entry(pid).or_default();
            if pusi {
                finish(buf, &mut out);
                buf.clear();
            }
            buf.extend_from_slice(pl);
        }
    }
    for buf in pes.values() {
        finish(buf, &mut out);
    }
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn packet(pid: u16, pusi: bool, body: &[u8]) -> Vec<u8> {
        let mut p = vec![0x47, ((pid >> 8) as u8 & 0x1f) | if pusi { 0x40 } else { 0 }, pid as u8];
        let room = PKT - 4;
        if body.len() >= room {
            p.push(0x10);
            p.extend_from_slice(&body[..room]);
        } else {
            // adaptation field stuffing to fill the packet
            p.push(0x30);
            let af = room - body.len() - 1;
            p.push(af as u8);
            if af > 0 {
                p.push(0);
                p.extend(std::iter::repeat(0xff).take(af - 1));
            }
            p.extend_from_slice(body);
        }
        p
    }

    /// A small transport stream: PAT, PMT (one ID3 stream on 0x102), then one tag at `pts`.
    pub(crate) fn ts_with_tag(tag: &[u8], pts: u64) -> Vec<u8> {
        let mut ts = Vec::new();
        let pat = [0u8, 0x00, 0xb0, 0x0d, 0, 1, 0xc1, 0, 0, 0, 1, 0xe1, 0x00, 0, 0, 0, 0];
        ts.extend(packet(0, true, &pat));
        let pmt = [
            0u8, 0x02, 0xb0, 0x17, 0, 1, 0xc1, 0, 0, 0xe1, 0x02, 0xf0, 0x00, // header, PCR PID, no info
            0x15, 0xe1, 0x02, 0xf0, 0x00, // ID3 stream
            0x0f, 0xe1, 0x01, 0xf0, 0x00, // AAC
            0, 0, 0, 0,
        ];
        ts.extend(packet(0x100, true, &pmt));
        let mut pes = vec![0, 0, 1, 0xbd, 0, 0, 0x84, 0x80, 5];
        pes.extend_from_slice(&[
            0x21 | (((pts >> 30) & 7) as u8) << 1,
            (pts >> 22) as u8,
            ((pts >> 14) as u8) | 1,
            (pts >> 7) as u8,
            ((pts << 1) as u8) | 1,
        ]);
        pes.extend_from_slice(tag);
        let mut first = true;
        for c in pes.chunks(PKT - 4) {
            ts.extend(packet(0x102, first, c));
            first = false;
        }
        ts
    }

    #[test]
    fn finds_the_tag_and_its_pts() {
        let tag = crate::id3::build_priv_tag("www.nielsen.com", &[b'A'; 300]);
        let ts = ts_with_tag(&tag, 900_000);
        assert!(is_ts(&ts));
        let got = id3_tags(&ts);
        assert_eq!(got, vec![TimedTag { pts: Some(900_000), tag }]);
    }
}
