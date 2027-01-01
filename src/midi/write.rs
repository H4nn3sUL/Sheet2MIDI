//! Standard MIDI File encoding and tie merging.

use super::parse::RawNote;
use std::collections::HashMap;

pub struct Event {
    pub tick: u32,
    pub order: u8,
    pub data: Vec<u8>,
}

pub fn varlen(mut n: u32, out: &mut Vec<u8>) {
    let mut buf = [0u8; 5];
    let mut i = 4;
    buf[i] = (n & 0x7F) as u8;
    n >>= 7;
    while n > 0 {
        i -= 1;
        buf[i] = ((n & 0x7F) | 0x80) as u8;
        n >>= 7;
    }
    out.extend_from_slice(&buf[i..]);
}

/// Serializes one track. Event order at equal ticks: meta, program, note-off,
/// note-on (so a repeated note is released before it is struck again).
pub fn track_bytes(mut events: Vec<Event>, end_tick: u32) -> Vec<u8> {
    events.sort_by(|a, b| a.tick.cmp(&b.tick).then(a.order.cmp(&b.order)));
    let mut data = Vec::new();
    let mut last = 0u32;
    for e in events {
        let tick = e.tick.max(last);
        varlen(tick - last, &mut data);
        data.extend_from_slice(&e.data);
        last = tick;
    }
    varlen(end_tick.saturating_sub(last), &mut data);
    data.extend_from_slice(&[0xFF, 0x2F, 0x00]);
    let mut out = Vec::with_capacity(data.len() + 8);
    out.extend_from_slice(b"MTrk");
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(&data);
    out
}

pub fn meta_text(kind: u8, text: &str) -> Vec<u8> {
    let mut bytes: Vec<u8> = Vec::new();
    for ch in text.chars() {
        let mut buf = [0u8; 4];
        let encoded = ch.encode_utf8(&mut buf);
        if bytes.len() + encoded.len() > 127 {
            break;
        }
        bytes.extend_from_slice(encoded.as_bytes());
    }
    let mut out = vec![0xFF, kind];
    varlen(bytes.len() as u32, &mut out);
    out.extend_from_slice(&bytes);
    out
}

pub fn tempo_meta(bpm: f64) -> Vec<u8> {
    let mpq = (60_000_000.0 / bpm.max(1.0)).round().clamp(1.0, 16_777_215.0) as u32;
    vec![0xFF, 0x51, 0x03, (mpq >> 16) as u8, (mpq >> 8) as u8, mpq as u8]
}

pub fn time_signature_meta(beats: u8, beat_type: u8) -> Vec<u8> {
    // Clocks per click and 32nd notes per quarter use the standard 24/8.
    vec![0xFF, 0x58, 0x04, beats, beat_type.trailing_zeros() as u8, 24, 8]
}

pub fn key_signature_meta(fifths: i8, mode: u8) -> Vec<u8> {
    vec![0xFF, 0x59, 0x02, fifths as u8, mode]
}

/// Joins tied notes into single sustained notes. Notes must carry absolute
/// start ticks. Returns notes sorted by (start, key).
pub fn merge_ties(mut notes: Vec<RawNote>) -> Vec<RawNote> {
    notes.sort_by(|a, b| {
        a.start
            .cmp(&b.start)
            .then(a.key.cmp(&b.key))
            .then(b.dur.cmp(&a.dur))
    });
    let mut out: Vec<RawNote> = Vec::with_capacity(notes.len());
    let mut active: HashMap<u8, usize> = HashMap::new();
    for n in notes {
        if n.tie_stop {
            if let Some(&idx) = active.get(&n.key) {
                let cur_end = out[idx].start.saturating_add(out[idx].dur);
                // Allow one tick of rounding difference between the tie ends.
                if n.start <= cur_end.saturating_add(1) {
                    let new_end = cur_end.max(n.start.saturating_add(n.dur));
                    out[idx].dur = new_end.saturating_sub(out[idx].start);
                    if !n.tie_start {
                        active.remove(&n.key);
                    }
                    continue;
                }
            }
        }
        let idx = out.len();
        let starts_tie = n.tie_start;
        let key = n.key;
        let mut nn = n;
        nn.tie_start = false;
        nn.tie_stop = false;
        out.push(nn);
        if starts_tie {
            active.insert(key, idx);
        }
    }
    out.sort_by_key(|n| (n.start, n.key));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn varlen_encodes_midi_examples() {
        let mut out = Vec::new();
        varlen(0, &mut out);
        assert_eq!(out, vec![0x00]);
        out.clear();
        varlen(0x7F, &mut out);
        assert_eq!(out, vec![0x7F]);
        out.clear();
        varlen(0x80, &mut out);
        assert_eq!(out, vec![0x81, 0x00]);
        out.clear();
        varlen(0x0FFF_FFFF, &mut out);
        assert_eq!(out, vec![0xFF, 0xFF, 0xFF, 0x7F]);
    }

    #[test]
    fn track_ends_with_eot_and_delta() {
        let events = vec![
            Event { tick: 0, order: 3, data: vec![0x90, 60, 80] },
            Event { tick: 480, order: 2, data: vec![0x80, 60, 64] },
        ];
        let bytes = track_bytes(events, 960);
        assert_eq!(&bytes[..4], b"MTrk");
        let len = u32::from_be_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize;
        assert_eq!(len, bytes.len() - 8);
        // 480 ticks of delta (0x83 0x60), end-of-track meta event, zero length.
        assert_eq!(&bytes[bytes.len() - 5..], &[0x83, 0x60, 0xFF, 0x2F, 0x00]);
    }
}
