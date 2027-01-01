//! MusicXML parsing into timed measure data.

use super::{push_warning, GRACE_TICKS, PPQ};
use roxmltree::Node;

#[derive(Clone, Debug)]
pub struct PartMeta {
    pub id: String,
    pub name: String,
    /// Zero-based GM program.
    pub program: u8,
    /// One-based MIDI channel from part-list, if given.
    pub channel: Option<u8>,
}

#[derive(Clone, Debug)]
pub struct RawNote {
    pub start: u32,
    pub dur: u32,
    pub key: u8,
    pub velocity: u8,
    pub tie_start: bool,
    pub tie_stop: bool,
}

#[derive(Clone, Debug, Default)]
pub struct MeasureData {
    pub notes: Vec<RawNote>,
    /// Tempo changes as (tick inside measure, quarter-note BPM).
    pub tempos: Vec<(u32, f64)>,
    pub time: Option<(u8, u8)>,
    pub key: Option<(i8, u8)>,
    pub len: u32,
}

pub struct PartData {
    pub name: String,
    pub program: u8,
    pub explicit_channel: Option<u8>,
    pub percussion: bool,
    pub measures: Vec<MeasureData>,
}

fn child<'a, 'i>(n: Node<'a, 'i>, tag: &str) -> Option<Node<'a, 'i>> {
    n.children().find(|c| c.has_tag_name(tag))
}

fn value<'a, 'i>(n: Node<'a, 'i>, tag: &str) -> Option<&'a str> {
    child(n, tag).and_then(|c| c.text()).map(str::trim)
}

fn has_desc(n: Node<'_, '_>, tag: &str) -> bool {
    n.descendants().any(|c| c.has_tag_name(tag))
}

fn has_tie(n: Node<'_, '_>, kind: &str) -> bool {
    n.children()
        .any(|c| c.has_tag_name("tie") && c.attribute("type") == Some(kind))
        || n.descendants()
            .any(|c| c.has_tag_name("tied") && c.attribute("type") == Some(kind))
}

fn step_semitone(step: &str) -> Option<i32> {
    match step {
        "C" => Some(0),
        "D" => Some(2),
        "E" => Some(4),
        "F" => Some(5),
        "G" => Some(7),
        "A" => Some(9),
        "B" => Some(11),
        _ => None,
    }
}

/// Converts a MusicXML duration (in divisions) to MIDI ticks.
pub fn to_ticks(duration: f64, divisions: f64) -> Result<u32, String> {
    if !divisions.is_finite() || divisions <= 0.0 {
        return Err("Invalid <divisions> value in score".into());
    }
    if !duration.is_finite() || duration < 0.0 {
        return Err("Invalid note duration".into());
    }
    let t = (duration * PPQ as f64 / divisions).round();
    if t > u32::MAX as f64 {
        return Err("Note duration is too large".into());
    }
    Ok(t as u32)
}

/// Dynamic marking → MIDI velocity.
fn dynamic_velocity(name: &str) -> Option<u8> {
    Some(match name {
        "pppppp" => 8,
        "ppppp" => 14,
        "pppp" => 20,
        "ppp" => 26,
        "pp" => 36,
        "p" => 48,
        "mp" => 64,
        "mf" => 80,
        "f" => 96,
        "ff" => 108,
        "fff" => 116,
        "ffff" => 122,
        "fffff" => 125,
        "ffffff" => 127,
        "sf" | "sfz" | "sffz" | "fz" => 108,
        "sfp" | "sfpp" | "fp" | "rf" | "rfz" => 92,
        "n" => 80,
        _ => return None,
    })
}

fn percent_velocity(percent: f64) -> u8 {
    (percent / 90.0 * 80.0).round().clamp(1.0, 127.0) as u8
}

fn beat_unit_quarters(unit: &str) -> Option<f64> {
    Some(match unit {
        "whole" => 4.0,
        "half" => 2.0,
        "quarter" => 1.0,
        "eighth" => 0.5,
        "16th" => 0.25,
        "32nd" => 0.125,
        "64th" => 0.0625,
        "128th" => 0.03125,
        "256th" => 0.015625,
        _ => return None,
    })
}

/// Quarter-note BPM described by a `<metronome>` element.
fn metronome_bpm(m: Node<'_, '_>) -> Option<f64> {
    let unit = value(m, "beat-unit")?;
    let mut quarters = beat_unit_quarters(unit)?;
    let dots = m.children().filter(|c| c.has_tag_name("beat-unit-dot")).count();
    let mut add = 0.5;
    let mut dotted = 0.0;
    for _ in 0..dots {
        dotted += add;
        add /= 2.0;
    }
    quarters *= 1.0 + dotted;
    let per_minute: f64 = value(m, "per-minute")?.parse().ok()?;
    if !per_minute.is_finite() || per_minute <= 0.0 {
        return None;
    }
    Some(per_minute * quarters)
}

fn parse_time(t: Node<'_, '_>) -> Option<(u8, u8)> {
    let beats_text = value(t, "beats")?;
    let digits: String = beats_text.chars().take_while(|c| c.is_ascii_digit()).collect();
    let beats: u8 = digits.parse().ok()?;
    let beat_type: u8 = value(t, "beat-type")?.parse().ok()?;
    if beats == 0 || beat_type == 0 || !beat_type.is_power_of_two() {
        return None;
    }
    Some((beats, beat_type))
}

fn parse_key(k: Node<'_, '_>) -> Option<(i8, u8)> {
    let fifths: i32 = value(k, "fifths")?.parse().ok()?;
    let mode = match value(k, "mode") {
        Some("minor") => 1,
        _ => 0,
    };
    Some((fifths.clamp(-127, 127) as i8, mode))
}

struct State {
    divisions: f64,
    transpose: i32,
    dynamic_vel: u8,
}

fn handle_direction(
    item: Node<'_, '_>,
    cursor: i64,
    state: &mut State,
    tempos: &mut Vec<(u32, f64)>,
    warnings: &mut Vec<String>,
) {
    let offset_ticks: i64 = value(item, "offset")
        .and_then(|v| v.parse::<f64>().ok())
        .filter(|v| v.is_finite())
        .map(|o| (o * PPQ as f64 / state.divisions.max(1e-9)).round() as i64)
        .unwrap_or(0);
    let mut dyn_velocity: Option<u8> = None;
    if let Some(d) = item.descendants().find(|n| n.has_tag_name("dynamics")) {
        if let Some(name) = d.children().find(|c| c.is_element()).map(|c| c.tag_name().name()) {
            dyn_velocity = dynamic_velocity(name);
        }
    }
    let sound = item.descendants().find(|n| n.has_tag_name("sound"));
    let sound_tempo = sound
        .and_then(|s| s.attribute("tempo"))
        .and_then(|v| v.trim().parse::<f64>().ok());
    let sound_dyn = sound
        .and_then(|s| s.attribute("dynamics"))
        .and_then(|v| v.trim().parse::<f64>().ok());
    if let Some(v) = dyn_velocity.or_else(|| sound_dyn.map(percent_velocity)) {
        state.dynamic_vel = v;
    }
    let metronome = item.descendants().find(|n| n.has_tag_name("metronome"));
    let bpm = sound_tempo.or_else(|| metronome.and_then(metronome_bpm));
    if let Some(b) = bpm {
        if b.is_finite() && (10.0..=1000.0).contains(&b) {
            let raw_tick = (cursor + offset_ticks).max(0) as u32;
            tempos.push((raw_tick, b));
        } else {
            push_warning(
                warnings,
                format!("Tempo {b:.0} BPM is outside 10-1000 BPM and was ignored"),
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_note(
    item: Node<'_, '_>,
    state: &mut State,
    cursor: &mut i64,
    last_start: &mut u32,
    max_end: &mut u32,
    notes: &mut Vec<RawNote>,
    percussion: &mut bool,
    warnings: &mut Vec<String>,
) -> Result<(), String> {
    // Cue notes are silent guide notes and do not advance the main cursor.
    if child(item, "cue").is_some() {
        return Ok(());
    }
    let is_chord = child(item, "chord").is_some();
    let is_grace = child(item, "grace").is_some();
    let mut dur = if is_grace {
        GRACE_TICKS.max(1)
    } else {
        let text = value(item, "duration").ok_or("A note is missing its <duration>")?;
        let d: f64 = text.parse().map_err(|_| "Invalid note duration")?;
        let ticks = to_ticks(d, state.divisions)?;
        if ticks == 0 {
            return Err("A note has zero duration; grace notes need <grace/>".into());
        }
        ticks
    };
    let start = if is_chord { *last_start } else { (*cursor).max(0) as u32 };
    if !is_chord {
        *last_start = start;
        if !is_grace {
            *cursor = cursor.saturating_add(dur as i64);
        }
    }
    *max_end = (*max_end).max(start.saturating_add(dur)).max((*cursor).max(0) as u32);
    if child(item, "rest").is_some() {
        return Ok(());
    }
    if !is_grace {
        if has_desc(item, "staccatissimo") {
            dur = (dur / 4).max(1);
        } else if has_desc(item, "staccato") {
            dur = (dur / 2).max(1);
        } else if has_desc(item, "spiccato") {
            dur = (dur / 3).max(1);
        }
    }
    let key_value: i32 = if let Some(p) = child(item, "pitch") {
        let step = value(p, "step").ok_or("A pitch is missing <step>")?;
        let base = step_semitone(step).ok_or_else(|| format!("Invalid pitch step '{step}'"))?;
        let octave: i32 = value(p, "octave")
            .ok_or("A pitch is missing <octave>")?
            .parse()
            .map_err(|_| "Invalid pitch octave")?;
        let alter: f64 = value(p, "alter").unwrap_or("0").parse().map_err(|_| "Invalid pitch alter")?;
        if !alter.is_finite() {
            return Err("Invalid pitch alter".into());
        }
        if alter.fract() != 0.0 {
            push_warning(warnings, "Microtonal pitches were rounded to the nearest semitone");
        }
        (octave + 1) * 12 + base + alter.round() as i32 + state.transpose
    } else if let Some(u) = child(item, "unpitched") {
        *percussion = true;
        if let Some(n) = value(u, "midi-unpitched") {
            n.parse::<i32>().map_err(|_| "Invalid <midi-unpitched> value")? - 1
        } else if let (Some(step), Some(oct)) = (value(u, "display-step"), value(u, "display-octave")) {
            let base = step_semitone(step).ok_or("Invalid <display-step>")?;
            let octave: i32 = oct.parse().map_err(|_| "Invalid <display-octave>")?;
            (octave + 1) * 12 + base
        } else {
            push_warning(warnings, "Unpitched notes without <midi-unpitched> were mapped to middle C");
            60
        }
    } else {
        return Err("A note has neither <pitch>, <unpitched> nor <rest>".into());
    };
    if !(0..=127).contains(&key_value) {
        push_warning(warnings, "Notes outside the MIDI range 0-127 were skipped");
        return Ok(());
    }
    let mut vel = item
        .attribute("dynamics")
        .and_then(|s| s.parse::<f64>().ok())
        .map(percent_velocity)
        .unwrap_or(state.dynamic_vel);
    if has_desc(item, "strong-accent") {
        vel = vel.saturating_add(22);
    } else if has_desc(item, "accent") {
        vel = vel.saturating_add(15);
    }
    if has_desc(item, "marcato") {
        vel = vel.saturating_add(18);
    }
    let velocity = vel.clamp(1, 127);
    let tie_start = !is_grace && has_tie(item, "start");
    let tie_stop = !is_grace && has_tie(item, "stop");
    notes.push(RawNote { start, dur, key: key_value as u8, velocity, tie_start, tie_stop });
    Ok(())
}

/// Reads `<score-part>` metadata (names, programs, channels).
pub fn parse_part_list(root: Node<'_, '_>) -> Vec<PartMeta> {
    let mut metas = Vec::new();
    let Some(list) = child(root, "part-list") else {
        return metas;
    };
    for sp in list.children().filter(|n| n.has_tag_name("score-part")) {
        let id = sp.attribute("id").unwrap_or("").to_string();
        let name = value(sp, "part-name").unwrap_or("").to_string();
        let inst = sp
            .children()
            .find(|n| n.has_tag_name("midi-instrument"))
            .or_else(|| sp.descendants().find(|n| n.has_tag_name("midi-instrument")));
        let channel = inst
            .and_then(|i| value(i, "midi-channel"))
            .and_then(|t| t.parse::<u8>().ok())
            .filter(|c| (1..=16).contains(c));
        let program = inst
            .and_then(|i| value(i, "midi-program"))
            .and_then(|t| t.parse::<u16>().ok())
            .map(|p| p.saturating_sub(1).min(127) as u8)
            .unwrap_or(0);
        metas.push(PartMeta { id, name, program, channel });
    }
    metas
}

/// Parses one `<part>` element. All durations become MIDI ticks relative to
/// each measure's start. Errors describe the problem in plain language.
pub fn parse_part(
    part_node: Node<'_, '_>,
    meta: Option<&PartMeta>,
    warnings: &mut Vec<String>,
) -> Result<PartData, String> {
    let mut state = State { divisions: 1.0, transpose: 0, dynamic_vel: 80 };
    let mut measures: Vec<MeasureData> = Vec::new();
    let mut percussion = meta.and_then(|m| m.channel) == Some(10);
    for measure in part_node.children().filter(|n| n.has_tag_name("measure")) {
        let mut notes: Vec<RawNote> = Vec::new();
        let mut tempos: Vec<(u32, f64)> = Vec::new();
        let mut time_sig: Option<(u8, u8)> = None;
        let mut key_sig: Option<(i8, u8)> = None;
        let mut cursor: i64 = 0;
        let mut last_start: u32 = 0;
        let mut max_end: u32 = 0;
        for item in measure.children().filter(|n| n.is_element()) {
            match item.tag_name().name() {
                "attributes" => {
                    if let Some(d) = child(item, "divisions") {
                        let parsed: f64 = d
                            .text()
                            .unwrap_or("")
                            .trim()
                            .parse()
                            .map_err(|_| "Invalid <divisions> value in score")?;
                        if !parsed.is_finite() || parsed <= 0.0 {
                            return Err("Invalid <divisions> value in score".into());
                        }
                        state.divisions = parsed;
                    }
                    if let Some(t) = child(item, "transpose") {
                        let chromatic: f64 = value(t, "chromatic").unwrap_or("0").parse().unwrap_or(0.0);
                        let octave: f64 = value(t, "octave-change").unwrap_or("0").parse().unwrap_or(0.0);
                        state.transpose = (chromatic + 12.0 * octave).round() as i32;
                    }
                    if let Some(t) = child(item, "time") {
                        if let Some(ts) = parse_time(t) {
                            time_sig = Some(ts);
                        }
                    }
                    if let Some(k) = child(item, "key") {
                        if let Some(ks) = parse_key(k) {
                            key_sig = Some(ks);
                        }
                    }
                }
                "direction" => {
                    handle_direction(item, cursor, &mut state, &mut tempos, warnings);
                }
                "backup" => {
                    let text = value(item, "duration").ok_or("A <backup> is missing its duration")?;
                    let d: f64 = text.parse().map_err(|_| "Invalid backup duration")?;
                    let ticks = to_ticks(d, state.divisions)? as i64;
                    cursor = (cursor - ticks).max(0);
                }
                "forward" => {
                    let text = value(item, "duration").ok_or("A <forward> is missing its duration")?;
                    let d: f64 = text.parse().map_err(|_| "Invalid forward duration")?;
                    let ticks = to_ticks(d, state.divisions)? as i64;
                    cursor = cursor.saturating_add(ticks);
                    max_end = max_end.max(cursor.max(0) as u32);
                }
                "note" => {
                    handle_note(
                        item,
                        &mut state,
                        &mut cursor,
                        &mut last_start,
                        &mut max_end,
                        &mut notes,
                        &mut percussion,
                        warnings,
                    )?;
                }
                _ => {}
            }
        }
        let len = max_end.max(cursor.max(0) as u32).max(1);
        measures.push(MeasureData { notes, tempos, time: time_sig, key: key_sig, len });
    }
    let fallback_name = part_node.attribute("id").unwrap_or("").to_string();
    Ok(PartData {
        name: meta.map(|m| m.name.clone()).filter(|n| !n.trim().is_empty()).unwrap_or(fallback_name),
        program: meta.map(|m| m.program).unwrap_or(0),
        explicit_channel: meta.and_then(|m| m.channel),
        percussion,
        measures,
    })
}
