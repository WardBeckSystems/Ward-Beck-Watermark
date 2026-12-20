// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! MPEG-TS (Moving Picture Experts Group Transport Stream) timed metadata: the ID3 (IDentify an MP3: the tag format)
//! tags that an HLS (HTTP (HyperText Transfer Protocol) Live Streaming) segment carries in its metadata PES
//! (Packetized Elementary Stream), named in the PMT (Program Map Table) with stream_type 0x15, each with its
//! presentation time stamp.
//!
//! Why a separate file: the transport stream demultiplexer is one job. lib.rs calls `is_transport_stream` and
//! `id3_tags` for each segment.

/// The size of a transport stream packet, in bytes. Why: the demultiplexer reads the stream in packets.
const PACKET_SIZE: usize = 188;

/// One ID3 tag from a transport stream, and its presentation time (90 kilohertz ticks), when it had one.
/// Why: the presentation time stamp gives the offset of the detection in the stream.
#[derive(Clone, Debug, PartialEq)]
pub struct TimedTag {
    pub presentation_timestamp: Option<u64>,
    pub tag: Vec<u8>,
}

/// Gives the payload of a packet after the adaptation field. `None` when the packet has no payload.
/// Why: the demultiplexer reads the PSI (Program Specific Information) sections and the PES data from the payload.
fn payload(packet: &[u8]) -> Option<&[u8]> {
    let adaptation_field_control = (packet[3] >> 4) & 3;
    match adaptation_field_control {
        1 => Some(&packet[4..]),
        3 => {
            let skip = 5 + packet[4] as usize;
            (skip <= PACKET_SIZE).then(|| &packet[skip..])
        }
        _ => None,
    }
}

/// Gives a PSI section (PAT (Program Association Table) / PMT) from a payload, after the pointer field, cut to its
/// section length. Why: the demultiplexer reads the packet identifiers from the PAT and the PMT.
fn section(packet_payload: &[u8]) -> Option<&[u8]> {
    let pointer_field = *packet_payload.first()? as usize;
    let section_bytes = packet_payload.get(1 + pointer_field..)?;
    if section_bytes.len() < 3 {
        return None;
    }
    let section_length = (((section_bytes[1] & 0x0f) as usize) << 8) | section_bytes[2] as usize;
    section_bytes.get(..(3 + section_length).min(section_bytes.len()))
}

/// Reads the presentation time stamp of a PES header, when it has one. Why: each tag carries its presentation time.
fn presentation_timestamp_of(packetized_stream: &[u8]) -> Option<u64> {
    if packetized_stream.len() < 14 || packetized_stream[7] & 0x80 == 0 {
        return None;
    }
    let timestamp_bytes = &packetized_stream[9..14];
    Some(
        (((timestamp_bytes[0] >> 1) & 0x07) as u64) << 30
            | (timestamp_bytes[1] as u64) << 22
            | ((timestamp_bytes[2] >> 1) as u64) << 15
            | (timestamp_bytes[3] as u64) << 7
            | (timestamp_bytes[4] >> 1) as u64,
    )
}

/// Reads the ID3 tags from one complete PES and adds them to `out`. Why: the demultiplexer calls it at the end of each
/// PES.
fn finish(packetized_stream: &[u8], out: &mut Vec<TimedTag>) {
    if packetized_stream.len() < 9 || packetized_stream[..3] != [0, 0, 1] {
        return;
    }
    let body = &packetized_stream[(9 + packetized_stream[8] as usize).min(packetized_stream.len())..];
    for tag in crate::id3::leading_tags(body) {
        out.push(TimedTag { presentation_timestamp: presentation_timestamp_of(packetized_stream), tag: tag.to_vec() });
    }
}

/// Tells if the data is a transport stream (a sync byte each 188 bytes). Why: a segment can also be packed audio.
pub fn is_transport_stream(data: &[u8]) -> bool {
    data.len() >= PACKET_SIZE && data[0] == 0x47 && (data.len() < 2 * PACKET_SIZE || data[PACKET_SIZE] == 0x47)
}

/// Gives each ID3 tag in the metadata streams of a transport stream.
/// Why: `nielsen_in_segment` reads the Nielsen tags from them.
pub fn id3_tags(data: &[u8]) -> Vec<TimedTag> {
    let mut program_map_packet_identifiers: Vec<u16> = Vec::new();
    let mut id3_packet_identifiers: Vec<u16> = Vec::new();
    let mut packetized_streams: std::collections::HashMap<u16, Vec<u8>> = Default::default();
    let mut out = Vec::new();
    for packet in data.chunks_exact(PACKET_SIZE) {
        if packet[0] != 0x47 {
            continue;
        }
        let payload_unit_start = packet[1] & 0x40 != 0;
        let packet_identifier = (((packet[1] & 0x1f) as u16) << 8) | packet[2] as u16;
        let Some(packet_payload) = payload(packet) else { continue };
        if packet_identifier == 0 && payload_unit_start {
            if let Some(association_section) = section(packet_payload) {
                // The PAT: the program loops come after the 8-byte header, the CRC (Cyclic Redundancy Check) is last.
                let loops = association_section.get(8..association_section.len().saturating_sub(4)).unwrap_or(&[]);
                for program_entry in loops.chunks_exact(4) {
                    let program_number = ((program_entry[0] as u16) << 8) | program_entry[1] as u16;
                    let map_packet_identifier = (((program_entry[2] & 0x1f) as u16) << 8) | program_entry[3] as u16;
                    if program_number != 0 && !program_map_packet_identifiers.contains(&map_packet_identifier) {
                        program_map_packet_identifiers.push(map_packet_identifier);
                    }
                }
            }
        } else if program_map_packet_identifiers.contains(&packet_identifier) && payload_unit_start {
            if let Some(map_section) = section(packet_payload) {
                if map_section.len() < 16 {
                    continue;
                }
                let program_information_length = (((map_section[10] & 0x0f) as usize) << 8) | map_section[11] as usize;
                let mut position = 12 + program_information_length;
                let end = map_section.len().saturating_sub(4);
                while position + 5 <= end {
                    let stream_type = map_section[position];
                    let elementary_packet_identifier =
                        (((map_section[position + 1] & 0x1f) as u16) << 8) | map_section[position + 2] as u16;
                    let elementary_information_length =
                        (((map_section[position + 3] & 0x0f) as usize) << 8) | map_section[position + 4] as usize;
                    if stream_type == 0x15 && !id3_packet_identifiers.contains(&elementary_packet_identifier) {
                        id3_packet_identifiers.push(elementary_packet_identifier);
                    }
                    position += 5 + elementary_information_length;
                }
            }
        } else if id3_packet_identifiers.contains(&packet_identifier) {
            let collected = packetized_streams.entry(packet_identifier).or_default();
            if payload_unit_start {
                finish(collected, &mut out);
                collected.clear();
            }
            collected.extend_from_slice(packet_payload);
        }
    }
    for collected in packetized_streams.values() {
        finish(collected, &mut out);
    }
    out
}

/// The unit test of the demultiplexer, and a builder of test streams for lib.rs.
#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Makes one transport stream packet, with stuffing when the body is short. Why: `transport_stream_with_tag`
    /// builds a stream.
    fn packet(packet_identifier: u16, payload_unit_start: bool, body: &[u8]) -> Vec<u8> {
        let mut packet = vec![
            0x47,
            ((packet_identifier >> 8) as u8 & 0x1f) | if payload_unit_start { 0x40 } else { 0 },
            packet_identifier as u8,
        ];
        let room = PACKET_SIZE - 4;
        if body.len() >= room {
            packet.push(0x10);
            packet.extend_from_slice(&body[..room]);
        } else {
            // Fill the packet with adaptation field stuffing.
            packet.push(0x30);
            let adaptation_field_length = room - body.len() - 1;
            packet.push(adaptation_field_length as u8);
            if adaptation_field_length > 0 {
                packet.push(0);
                packet.extend(std::iter::repeat(0xff).take(adaptation_field_length - 1));
            }
            packet.extend_from_slice(body);
        }
        packet
    }

    /// Makes a small transport stream: PAT, PMT (one ID3 stream on 0x102), then one tag at `presentation_timestamp`.
    pub(crate) fn transport_stream_with_tag(tag: &[u8], presentation_timestamp: u64) -> Vec<u8> {
        let mut stream = Vec::new();
        let association_table = [0u8, 0x00, 0xb0, 0x0d, 0, 1, 0xc1, 0, 0, 0, 1, 0xe1, 0x00, 0, 0, 0, 0];
        stream.extend(packet(0, true, &association_table));
        let map_table = [
            0u8, 0x02, 0xb0, 0x17, 0, 1, 0xc1, 0, 0, 0xe1, 0x02, 0xf0, 0x00, // header, clock reference identifier, no information
            0x15, 0xe1, 0x02, 0xf0, 0x00, // ID3 stream
            0x0f, 0xe1, 0x01, 0xf0, 0x00, // AAC (Advanced Audio Coding)
            0, 0, 0, 0,
        ];
        stream.extend(packet(0x100, true, &map_table));
        let mut packetized_stream = vec![0, 0, 1, 0xbd, 0, 0, 0x84, 0x80, 5];
        packetized_stream.extend_from_slice(&[
            0x21 | (((presentation_timestamp >> 30) & 7) as u8) << 1,
            (presentation_timestamp >> 22) as u8,
            ((presentation_timestamp >> 14) as u8) | 1,
            (presentation_timestamp >> 7) as u8,
            ((presentation_timestamp << 1) as u8) | 1,
        ]);
        packetized_stream.extend_from_slice(tag);
        let mut first = true;
        for packet_body in packetized_stream.chunks(PACKET_SIZE - 4) {
            stream.extend(packet(0x102, first, packet_body));
            first = false;
        }
        stream
    }

    /// Checks that the demultiplexer finds the tag and its presentation time stamp.
    #[test]
    fn finds_the_tag_and_its_presentation_timestamp() {
        let tag = crate::id3::build_priv_tag("www.nielsen.com", &[b'A'; 300]);
        let stream = transport_stream_with_tag(&tag, 900_000);
        assert!(is_transport_stream(&stream));
        let got = id3_tags(&stream);
        assert_eq!(got, vec![TimedTag { presentation_timestamp: Some(900_000), tag }]);
    }
}
