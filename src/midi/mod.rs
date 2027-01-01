//! Native MusicXML -> Standard MIDI File converter.
//!
//! Produces format 1 files with 480 ticks per quarter note: a conductor track
//! (tempo map, time and key signatures) followed by one track per part.
//! It handles chords, multiple voices (backup/forward), ties, repeats and
//! volta endings, dynamics, accents, staccato, grace notes, transposing
//! instruments, unpitched percussion, tempo markings (including dotted units)
//! and both `<sound tempo>` and `<metronome>`.

mod parse;
mod repeat;
mod write;

use parse::{parse_part, parse_part_list, PartData, RawNote};
use repeat::{collect_repeat_info, expand_measures, identity};
use roxmltree::{Document, Node, ParsingOptions};
use std::collections::BTreeMap;
use write::{
    key_signature_meta, merge_ties, meta_text, tempo_meta, time_signature_meta, track_bytes, Event,
};

pub const PPQ: u32 = 480;
const DEFAULT_BPM: f64 = 120.0;
const GRACE_TICKS: u32 = PPQ / 8;

#[derive(Clone, Debug)]
pub struct MidiResult {
    pub bytes: Vec<u8>,
    /// Number of sounding notes after tie merging.
    pub notes: usize,
    pub tracks: usize,
    /// Length of the piece in MIDI ticks (480 per quarter note).
    pub duration_ticks: u32,
    /// Number of measures after expanding repeats and endings.
    pub measure_count: usize,
    pub warnings: Vec<String>,
}

pub(super) fn push_warning(warnings: &mut Vec<String>, message: impl Into<String>) {
    let message = message.into();
    if warnings.len() < 40 && !warnings.contains(&message) {
        warnings.push(message);
    }
}

fn measure_bases(part: &PartData, expanded: &[usize]) -> Vec<u32> {
    let mut bases = Vec::with_capacity(expanded.len());
    let mut t = 0u32;
    for &mi in expanded {
        bases.push(t);
        t = t.saturating_add(part.measures[mi].len);
    }
    bases
}

struct TrackData {
    channel: u8,
    program: u8,
    percussion: bool,
    name: String,
    notes: Vec<RawNote>,
}

/// Converts a partwise MusicXML string into a complete MIDI file.
/// The score's own tempo markings are used; a missing tempo defaults to 120 BPM.
pub fn convert(xml: &str) -> Result<MidiResult, String> {
    let doc = Document::parse_with_options(
        xml,
        ParsingOptions { allow_dtd: true, ..Default::default() },
    )
    .map_err(|e| format!("Invalid MusicXML: {e}"))?;
    let root = doc.root_element();
    if root.has_tag_name("score-timewise") {
        return Err("Timewise MusicXML is not supported; please use partwise MusicXML".into());
    }
    if !root.has_tag_name("score-partwise") {
        return Err("Expected partwise MusicXML (score-partwise)".into());
    }
    let metas = parse_part_list(root);
    let mut warnings: Vec<String> = Vec::new();
    let part_nodes: Vec<Node<'_, '_>> = root.children().filter(|n| n.has_tag_name("part")).collect();
    if part_nodes.is_empty() {
        return Err("Score contains no parts".into());
    }
    let mut parts: Vec<PartData> = Vec::with_capacity(part_nodes.len());
    for (i, node) in part_nodes.iter().enumerate() {
        let id = node.attribute("id").unwrap_or("");
        let meta = metas.iter().find(|m| m.id == id).or_else(|| metas.get(i));
        parts.push(parse_part(*node, meta, &mut warnings)?);
    }
    let measure_count = parts[0].measures.len();
    if measure_count == 0 {
        return Err("Score contains no measures".into());
    }
    for p in &parts {
        if p.measures.len() != measure_count {
            return Err(format!(
                "Parts have different measure counts ({} vs {})",
                measure_count,
                p.measures.len()
            ));
        }
    }

    // Repeats and endings are taken from the first part that carries them.
    let mut expanded = identity(measure_count);
    for node in &part_nodes {
        let (info, any) = collect_repeat_info(*node, measure_count);
        if any {
            expanded = expand_measures(&info)?;
            break;
        }
    }

    let has_jumps = part_nodes.iter().any(|node| {
        node.descendants().any(|n| {
            n.has_tag_name("sound")
                && ["dacapo", "dalsegno", "fine", "tocoda", "segno", "coda"]
                    .iter()
                    .any(|a| n.attribute(*a).is_some())
        })
    });
    if has_jumps {
        push_warning(
            &mut warnings,
            "D.C./D.S./Fine jumps are not expanded; repeats and volta endings are.",
        );
    }

    // MIDI channels: drums on 10, melodic parts on the remaining channels.
    let mut channels: Vec<u8> = Vec::with_capacity(parts.len());
    let mut used = [false; 16];
    let mut overflow = false;
    for p in &parts {
        let channel = if p.percussion {
            used[9] = true;
            9
        } else {
            let explicit = p
                .explicit_channel
                .filter(|c| (1..=16).contains(c) && *c != 10)
                .map(|c| c - 1)
                .filter(|c| !used[*c as usize]);
            match explicit {
                Some(c) => {
                    used[c as usize] = true;
                    c
                }
                None => match (0u8..16).find(|c| *c != 9 && !used[*c as usize]) {
                    Some(c) => {
                        used[c as usize] = true;
                        c
                    }
                    None => {
                        overflow = true;
                        0
                    }
                },
            }
        };
        channels.push(channel);
    }
    if overflow {
        push_warning(&mut warnings, "More than 15 melodic parts share MIDI channels");
    }

    // Tempo map: prefer the first part that has any tempo markings.
    let tempo_part_idx = if parts[0].measures.iter().any(|m| !m.tempos.is_empty()) {
        0
    } else {
        parts
            .iter()
            .position(|p| p.measures.iter().any(|m| !m.tempos.is_empty()))
            .unwrap_or(0)
    };
    let mut tempo_map: BTreeMap<u32, f64> = BTreeMap::new();
    {
        let bases = measure_bases(&parts[tempo_part_idx], &expanded);
        for (k, &mi) in expanded.iter().enumerate() {
            for &(raw, bpm) in &parts[tempo_part_idx].measures[mi].tempos {
                tempo_map.entry(bases[k].saturating_add(raw)).or_insert(bpm);
            }
        }
    }
    if tempo_map.is_empty() {
        tempo_map.insert(0, DEFAULT_BPM);
    }

    // Time and key signatures come from the first part.
    let mut time_events: Vec<(u32, (u8, u8))> = Vec::new();
    let mut key_events: Vec<(u32, (i8, u8))> = Vec::new();
    {
        let bases = measure_bases(&parts[0], &expanded);
        let mut last_time: Option<(u8, u8)> = None;
        let mut last_key: Option<(i8, u8)> = None;
        for (k, &mi) in expanded.iter().enumerate() {
            if let Some(t) = parts[0].measures[mi].time {
                if last_time != Some(t) {
                    time_events.push((bases[k], t));
                    last_time = Some(t);
                }
            }
            if let Some(ks) = parts[0].measures[mi].key {
                if last_key != Some(ks) {
                    key_events.push((bases[k], ks));
                    last_key = Some(ks);
                }
            }
        }
    }

    // Notes per part, shifted to absolute ticks and with ties merged.
    let mut tracks_data: Vec<TrackData> = Vec::with_capacity(parts.len());
    let mut total_notes = 0usize;
    let mut total_ticks: u32 = 0;
    for (pi, part) in parts.iter().enumerate() {
        let bases = measure_bases(part, &expanded);
        let mut absolute: Vec<RawNote> = Vec::new();
        for (k, &mi) in expanded.iter().enumerate() {
            let base = bases[k];
            for n in &part.measures[mi].notes {
                let mut nn = n.clone();
                nn.start = base.saturating_add(n.start);
                absolute.push(nn);
            }
        }
        let merged = merge_ties(absolute);
        for n in &merged {
            total_ticks = total_ticks.max(n.start.saturating_add(n.dur));
        }
        total_notes += merged.len();
        if let (Some(&last_base), Some(&last_mi)) = (bases.last(), expanded.last()) {
            total_ticks = total_ticks.max(last_base.saturating_add(part.measures[last_mi].len));
        }
        tracks_data.push(TrackData {
            channel: channels[pi],
            program: part.program,
            percussion: part.percussion,
            name: part.name.trim().to_string(),
            notes: merged,
        });
    }
    for &tick in tempo_map.keys() {
        total_ticks = total_ticks.max(tick);
    }
    for &(tick, _) in &time_events {
        total_ticks = total_ticks.max(tick);
    }
    for &(tick, _) in &key_events {
        total_ticks = total_ticks.max(tick);
    }
    if total_notes == 0 {
        return Err("No notes found in the score".into());
    }
    total_ticks = total_ticks.max(PPQ).min(0x0FFF_FFFF);

    // Header: format 1, conductor track + one track per part.
    let mut out: Vec<u8> = Vec::with_capacity(1024 + total_notes * 16);
    out.extend_from_slice(b"MThd");
    out.extend_from_slice(&6u32.to_be_bytes());
    out.extend_from_slice(&1u16.to_be_bytes());
    out.extend_from_slice(&((tracks_data.len() + 1) as u16).to_be_bytes());
    out.extend_from_slice(&(PPQ as u16).to_be_bytes());

    let mut conductor = vec![Event { tick: 0, order: 0, data: meta_text(0x03, "Sheet2MIDI Conductor") }];
    for (&tick, &bpm) in &tempo_map {
        conductor.push(Event { tick, order: 1, data: tempo_meta(bpm) });
    }
    for &(tick, (beats, beat_type)) in &time_events {
        conductor.push(Event { tick, order: 2, data: time_signature_meta(beats, beat_type) });
    }
    for &(tick, (fifths, mode)) in &key_events {
        conductor.push(Event { tick, order: 3, data: key_signature_meta(fifths, mode) });
    }
    out.extend_from_slice(&track_bytes(conductor, total_ticks));

    for td in &tracks_data {
        let name = if td.name.is_empty() { "Part" } else { td.name.as_str() };
        let mut events = vec![Event { tick: 0, order: 0, data: meta_text(0x03, name) }];
        if !td.percussion {
            events.push(Event {
                tick: 0,
                order: 1,
                data: vec![0xC0 | td.channel, td.program & 0x7F],
            });
        }
        for n in &td.notes {
            events.push(Event {
                tick: n.start,
                order: 3,
                data: vec![0x90 | td.channel, n.key & 0x7F, n.velocity.clamp(1, 127)],
            });
            events.push(Event {
                tick: n.start.saturating_add(n.dur),
                order: 2,
                data: vec![0x80 | td.channel, n.key & 0x7F, 64],
            });
        }
        out.extend_from_slice(&track_bytes(events, total_ticks));
    }

    Ok(MidiResult {
        bytes: out,
        notes: total_notes,
        tracks: tracks_data.len() + 1,
        duration_ticks: total_ticks,
        measure_count: expanded.len(),
        warnings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIMPLE: &str = r#"<score-partwise><part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions></attributes><note><pitch><step>C</step><octave>4</octave></pitch><duration>1</duration></note></measure></part></score-partwise>"#;

    #[test]
    fn simple_note_produces_midi() {
        let r = convert(SIMPLE).unwrap();
        assert_eq!(&r.bytes[..4], b"MThd");
        assert_eq!(r.notes, 1);
        assert_eq!(r.tracks, 2);
        assert_eq!(r.measure_count, 1);
        assert!(r.bytes.windows(3).any(|w| w == [0x90, 60, 80]));
        assert!(r.bytes.windows(3).any(|w| w == [0x80, 60, 64]));
        // Default 120 BPM = 500000 microseconds per quarter = 0x07A120.
        assert!(r.bytes.windows(6).any(|w| w == [0xFF, 0x51, 0x03, 0x07, 0xA1, 0x20]));
    }

    #[test]
    fn rejects_invalid_documents() {
        assert!(convert("<score-timewise/>").unwrap_err().contains("Timewise"));
        assert!(convert("<foo/>").unwrap_err().contains("partwise"));
        assert!(convert("not xml").is_err());
        assert!(convert("<score-partwise><part-list/></score-partwise>").is_err());
        let no_notes = r#"<score-partwise><part-list><score-part id="P1"><part-name>P</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions></attributes><note><rest/><duration>4</duration></note></measure></part></score-partwise>"#;
        assert!(convert(no_notes).unwrap_err().contains("No notes"));
    }

    #[test]
    fn includes_repeats_dynamics_and_ties() {
        let xml = r#"<score-partwise><part-list><score-part id="P1"><part-name>P</part-name></score-part></part-list><part id="P1">
        <measure number="1"><attributes><divisions>1</divisions></attributes><barline location="left"><repeat direction="forward"/></barline>
          <direction><direction-type><dynamics><f/></dynamics></direction-type></direction>
          <note><pitch><step>C</step><octave>4</octave></pitch><duration>2</duration><tie type="start"/></note>
          <note><pitch><step>C</step><octave>4</octave></pitch><duration>2</duration><tie type="stop"/></note>
        </measure>
        <measure number="2"><barline location="right"><repeat direction="backward"/></barline>
          <note><pitch><step>E</step><octave>4</octave></pitch><duration>4</duration></note>
        </measure></part></score-partwise>"#;
        let r = convert(xml).unwrap();
        // Tie merges C4 (960 ticks) + E4, repeated twice = 4 notes.
        assert_eq!(r.notes, 4);
        assert_eq!(r.measure_count, 4);
        assert!(!r.warnings.iter().any(|w| w.contains("MuseScore")));
        // First note velocity follows forte (96).
        assert!(r.bytes.windows(3).any(|w| w == [0x90, 60, 96]));
    }
}
