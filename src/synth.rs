//! Built-in MIDI -> WAV renderer (44.1 kHz, 16-bit mono PCM).
//!
//! A small General MIDI flavoured software synth: no SoundFont, no external
//! tool. Piano-like, organ, guitar, bass, strings, brass, reed, flute, synth
//! and drum voices are approximated with additive oscillators and ADSR
//! envelopes. Tempo changes, program changes and note on/off are honoured.

use std::collections::{BTreeMap, HashMap};

pub const SAMPLE_RATE: u32 = 44_100;
const MAX_SECONDS: f64 = 1200.0;

fn read_varlen(data: &[u8], pos: &mut usize) -> Result<u32, String> {
    let mut value = 0u32;
    for _ in 0..4 {
        let byte = *data.get(*pos).ok_or("Unexpected end of MIDI data")?;
        *pos += 1;
        value = (value << 7) | (byte & 0x7F) as u32;
        if byte & 0x80 == 0 {
            return Ok(value);
        }
    }
    Err("Invalid variable-length quantity in MIDI data".into())
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum RawKind {
    Tempo,
    Program,
    Off,
    On,
}

#[derive(Clone, Copy)]
struct RawEvent {
    tick: u64,
    kind: RawKind,
    a: u8,
    b: u8,
    c: u32,
}

#[derive(Clone, Copy)]
struct Note {
    start_s: f64,
    dur_s: f64,
    channel: u8,
    key: u8,
    velocity: u8,
    program: u8,
}

/// Returns (ppq, events from all tracks with absolute ticks).
fn parse_events(midi: &[u8]) -> Result<(u32, Vec<RawEvent>, u64), String> {
    if midi.len() < 14 || &midi[..4] != b"MThd" {
        return Err("Not a MIDI file (missing MThd header)".into());
    }
    let header_len = u32::from_be_bytes([midi[4], midi[5], midi[6], midi[7]]) as usize;
    if header_len < 6 || midi.len() < 8 + header_len {
        return Err("Invalid MIDI header".into());
    }
    let format = u16::from_be_bytes([midi[8], midi[9]]);
    if format > 1 {
        return Err(format!("Unsupported MIDI format {format}"));
    }
    let ntrks = u16::from_be_bytes([midi[10], midi[11]]) as usize;
    let division = u16::from_be_bytes([midi[12], midi[13]]);
    if division & 0x8000 != 0 || division == 0 {
        return Err("SMPTE MIDI timing is not supported".into());
    }
    let ppq = division as u32;
    let mut events: Vec<RawEvent> = Vec::new();
    let mut pos = 8 + header_len;
    let mut max_tick = 0u64;
    for _ in 0..ntrks {
        if pos + 8 > midi.len() || &midi[pos..pos + 4] != b"MTrk" {
            return Err("Corrupt MIDI track chunk".into());
        }
        let len = u32::from_be_bytes([midi[pos + 4], midi[pos + 5], midi[pos + 6], midi[pos + 7]]) as usize;
        pos += 8;
        let end = pos.checked_add(len).filter(|e| *e <= midi.len()).ok_or("Corrupt MIDI track length")?;
        let mut tick = 0u64;
        let mut running: Option<u8> = None;
        while pos < end {
            let delta = read_varlen(midi, &mut pos)? as u64;
            tick = tick.saturating_add(delta);
            max_tick = max_tick.max(tick);
            let first = *midi.get(pos).ok_or("Unexpected end of MIDI track")?;
            let status = if first & 0x80 != 0 {
                pos += 1;
                first
            } else {
                running.ok_or("MIDI running status without a status byte")?
            };
            match status {
                0xFF => {
                    let kind = *midi.get(pos).ok_or("Truncated MIDI meta event")?;
                    pos += 1;
                    let mlen = read_varlen(midi, &mut pos)? as usize;
                    let data = midi.get(pos..pos + mlen).ok_or("Truncated MIDI meta event")?;
                    pos += mlen;
                    if kind == 0x2F {
                        break;
                    }
                    if kind == 0x51 && mlen == 3 {
                        let mpq = ((data[0] as u32) << 16) | ((data[1] as u32) << 8) | data[2] as u32;
                        if mpq > 0 {
                            events.push(RawEvent { tick, kind: RawKind::Tempo, a: 0, b: 0, c: mpq });
                        }
                    }
                    running = None;
                }
                0xF0 | 0xF7 => {
                    let slen = read_varlen(midi, &mut pos)? as usize;
                    pos = pos.checked_add(slen).filter(|p| *p <= end).ok_or("Truncated MIDI SysEx event")?;
                    running = None;
                }
                0x80..=0xEF => {
                    running = Some(status);
                    let channel = status & 0x0F;
                    let kind = status & 0xF0;
                    let d1 = *midi.get(pos).ok_or("Truncated MIDI channel message")?;
                    pos += 1;
                    let d2 = if matches!(kind, 0xC0 | 0xD0) {
                        0
                    } else {
                        let v = *midi.get(pos).ok_or("Truncated MIDI channel message")?;
                        pos += 1;
                        v
                    };
                    match kind {
                        0x90 if d2 > 0 => {
                            events.push(RawEvent { tick, kind: RawKind::On, a: channel, b: d1 & 0x7F, c: d2 as u32 });
                        }
                        0x80 | 0x90 => {
                            events.push(RawEvent { tick, kind: RawKind::Off, a: channel, b: d1 & 0x7F, c: 0 });
                        }
                        0xC0 => {
                            events.push(RawEvent { tick, kind: RawKind::Program, a: channel, b: d1 & 0x7F, c: 0 });
                        }
                        _ => {}
                    }
                }
                _ => return Err(format!("Unsupported MIDI status byte 0x{status:02X}")),
            }
        }
        pos = end;
    }
    Ok((ppq, events, max_tick))
}

/// Collects sounding notes and converts their ticks to seconds.
fn collect_notes(ppq: u32, mut events: Vec<RawEvent>, last_tick: u64) -> Vec<Note> {
    events.sort_by_key(|e| (e.tick, e.kind));
    let mut program = [0u8; 16];
    let mut active: HashMap<(u8, u8), (u64, u8, u8)> = HashMap::new();
    let mut raw_notes: Vec<(u64, u64, u8, u8, u8, u8)> = Vec::new();
    let mut tempos: BTreeMap<u64, u32> = BTreeMap::new();
    let end_tick = last_tick + ppq as u64;
    for e in &events {
        match e.kind {
            RawKind::Tempo => {
                tempos.entry(e.tick).or_insert(e.c);
            }
            RawKind::Program => program[e.a as usize & 15] = e.b,
            RawKind::Off => {
                if let Some((start, vel, prog)) = active.remove(&(e.a, e.b)) {
                    raw_notes.push((start, e.tick, e.a, e.b, vel, prog));
                }
            }
            RawKind::On => {
                if let Some((start, vel, prog)) = active.remove(&(e.a, e.b)) {
                    raw_notes.push((start, e.tick, e.a, e.b, vel, prog));
                }
                active.insert((e.a, e.b), (e.tick, e.c as u8, program[e.a as usize & 15]));
            }
        }
    }
    for ((ch, key), (start, vel, prog)) in active {
        raw_notes.push((start, end_tick.max(start + 1), ch, key, vel, prog));
    }
    // Tempo map: (start tick, seconds at that tick, seconds per tick).
    let mut segments: Vec<(u64, f64, f64)> = Vec::new();
    let mut cur_mpq = 500_000u32;
    let mut prev_tick = 0u64;
    let mut seconds = 0.0f64;
    if let Some(&mpq) = tempos.get(&0) {
        cur_mpq = mpq;
    }
    segments.push((0, 0.0, cur_mpq as f64 / 1_000_000.0 / ppq as f64));
    for (&tick, &mpq) in tempos.iter().filter(|(t, _)| **t > 0) {
        seconds += (tick - prev_tick) as f64 * segments.last().unwrap().2;
        prev_tick = tick;
        cur_mpq = mpq;
        segments.push((tick, seconds, cur_mpq as f64 / 1_000_000.0 / ppq as f64));
    }
    let sec_at = |tick: u64| -> f64 {
        let idx = match segments.binary_search_by_key(&tick, |s| s.0) {
            Ok(i) => i,
            Err(0) => 0,
            Err(i) => i - 1,
        };
        let (t0, s0, rate) = segments[idx];
        s0 + (tick - t0) as f64 * rate
    };
    let mut notes = Vec::with_capacity(raw_notes.len());
    for (start, end, channel, key, velocity, prog) in raw_notes {
        let start_s = sec_at(start);
        let end_s = sec_at(end.max(start + 1));
        if start_s >= MAX_SECONDS || end_s <= start_s {
            continue;
        }
        notes.push(Note {
            start_s,
            dur_s: (end_s - start_s).min(MAX_SECONDS - start_s),
            channel,
            key,
            velocity,
            program: prog,
        });
    }
    notes.sort_by(|a, b| a.start_s.total_cmp(&b.start_s));
    notes
}

#[derive(Clone, Copy, PartialEq)]
enum Inst {
    Piano,
    Bell,
    Organ,
    Guitar,
    Bass,
    Strings,
    Brass,
    Reed,
    Flute,
    Synth,
    Drums,
}

fn instrument(program: u8, channel: u8) -> Inst {
    if channel == 9 {
        return Inst::Drums;
    }
    match program {
        0..=7 => Inst::Piano,
        8..=15 => Inst::Bell,
        16..=23 => Inst::Organ,
        24..=31 => Inst::Guitar,
        32..=39 => Inst::Bass,
        40..=55 => Inst::Strings,
        56..=63 => Inst::Brass,
        64..=71 => Inst::Reed,
        72..=79 => Inst::Flute,
        _ => Inst::Synth,
    }
}

fn xorshift(state: &mut u32) -> f64 {
    let mut x = *state;
    x ^= x << 13;
    x ^= x >> 17;
    x ^= x << 5;
    *state = x;
    (x as f64 / u32::MAX as f64) * 2.0 - 1.0
}

fn sine(cycles: f64) -> f64 {
    (cycles * std::f64::consts::TAU).sin()
}

fn render_drum(buf: &mut [f32], note: &Note, start_i: usize) {
    let (freq, noise_mix, decay, sweep, noise_decay) = match note.key {
        35 | 36 => (115.0, 0.04, 16.0, 0.65, 40.0),           // kick
        38 | 40 => (185.0, 0.85, 22.0, 0.0, 16.0),            // snare
        41 | 43 => (150.0, 0.05, 12.0, 0.25, 30.0),           // low tom
        45 | 47 => (190.0, 0.05, 14.0, 0.25, 30.0),           // mid tom
        48 | 50 => (230.0, 0.05, 16.0, 0.25, 30.0),           // high tom
        42 | 44 => (0.0, 1.0, 80.0, 0.0, 75.0),               // closed hi-hat
        46 => (0.0, 1.0, 22.0, 0.0, 20.0),                    // open hi-hat
        49 | 52 | 55 | 57 => (0.0, 1.0, 6.0, 0.0, 6.5),       // crash / splash
        51 | 59 => (0.0, 1.0, 3.0, 0.0, 4.5),                 // ride
        _ => (200.0, 0.6, 24.0, 0.1, 24.0),
    };
    let amp = (note.velocity as f64 / 127.0).powf(1.3) * 0.5;
    let len = (0.9 * SAMPLE_RATE as f64) as usize;
    let mut phase = 0.0f64;
    let mut noise_state = (note.key as u32 + 1).wrapping_mul(2654435761).max(1);
    let mut t = 0.0f64;
    for i in 0..len {
        let idx = start_i + i;
        if idx >= buf.len() {
            break;
        }
        let f = freq * (1.0 + sweep * (-t * 28.0).exp());
        if f > 0.0 {
            phase += f / SAMPLE_RATE as f64;
        }
        let tone = if f > 0.0 { sine(phase) } else { 0.0 };
        let noise = xorshift(&mut noise_state);
        let env = (-t * decay).exp();
        let nenv = (-t * noise_decay).exp();
        let sample = (tone * (1.0 - noise_mix) * env + noise * noise_mix * nenv) * amp;
        buf[idx] += sample as f32;
        t += 1.0 / SAMPLE_RATE as f64;
    }
}

fn render_voice(buf: &mut [f32], note: &Note, start_i: usize) {
    let inst = instrument(note.program, note.channel);
    if inst == Inst::Drums {
        render_drum(buf, note, start_i);
        return;
    }
    let (attack, decay, sustain, release, gain) = match inst {
        Inst::Piano => (0.004, 1.5, 0.22, 0.12, 2.4),
        Inst::Bell => (0.002, 0.7, 0.0, 0.35, 1.7),
        Inst::Organ => (0.012, 0.08, 0.9, 0.06, 1.35),
        Inst::Guitar => (0.003, 1.1, 0.08, 0.1, 2.2),
        Inst::Bass => (0.005, 0.9, 0.35, 0.08, 2.0),
        Inst::Strings => (0.09, 0.5, 0.8, 0.14, 1.15),
        Inst::Brass => (0.03, 0.35, 0.75, 0.1, 1.25),
        Inst::Reed => (0.03, 0.4, 0.8, 0.08, 1.25),
        Inst::Flute => (0.05, 0.3, 0.85, 0.09, 1.5),
        Inst::Synth => (0.006, 0.3, 0.65, 0.1, 1.2),
        Inst::Drums => (0.001, 0.1, 1.0, 0.01, 1.0),
    };
    let freq = 440.0 * 2f64.powf((note.key as f64 - 69.0) / 12.0);
    let nyquist_limit = 16_000.0;
    let amp = (note.velocity as f64 / 127.0).powf(1.4) * 0.24 * gain;
    let dur_i = ((note.dur_s as f64) * SAMPLE_RATE as f64).round() as usize;
    let rel_i = (release * SAMPLE_RATE as f64).max(1.0) as usize;
    let total = dur_i + rel_i;
    // Level at the moment the key is released, used for the release ramp.
    let dur_s = note.dur_s;
    let level_at_release = if dur_s <= attack {
        dur_s / attack
    } else {
        sustain + (1.0 - sustain) * (-(dur_s - attack) / decay).exp()
    };
    let inc = freq / SAMPLE_RATE as f64;
    let mut phase = 0.0f64;
    let mut noise_state = (note.key as u32).wrapping_mul(747_796_405).wrapping_add(2_891_336_453).max(1);
    let mut t = 0.0f64;
    let dt = 1.0 / SAMPLE_RATE as f64;
    for i in 0..total {
        let idx = start_i + i;
        if idx >= buf.len() {
            break;
        }
        let env = if i < dur_i {
            if t < attack {
                t / attack
            } else {
                sustain + (1.0 - sustain) * (-(t - attack) / decay).exp()
            }
        } else {
            let tr = (i - dur_i) as f64 * dt;
            let frac = 1.0 - tr / release;
            if frac <= 0.0 {
                break;
            }
            level_at_release * (frac * frac)
        };
        let mut noise = 0.0f64;
        if inst == Inst::Flute || inst == Inst::Drums {
            noise = xorshift(&mut noise_state);
        }
        let p = phase;
        let wave = match inst {
            Inst::Piano => {
                sine(p)
                    + 0.45 * (-t * 3.0).exp() * sine(2.0 * p)
                    + 0.22 * (-t * 5.0).exp() * sine(3.0 * p)
                    + 0.10 * (-t * 8.0).exp() * sine(4.0 * p)
            }
            Inst::Bell => {
                let index = 1.6 * (-t * 3.5).exp();
                sine(p + index * sine(3.01 * p))
            }
            Inst::Organ => {
                sine(p) + 0.5 * sine(2.0 * p) + 0.33 * sine(3.0 * p) + 0.22 * sine(4.0 * p) + 0.12 * sine(6.0 * p)
            }
            Inst::Guitar => {
                let mut s = 0.0;
                for k in 1..=6 {
                    let kf = k as f64 * freq;
                    if kf > nyquist_limit {
                        break;
                    }
                    s += (1.0 / k as f64) * (-t * (1.2 + 1.1 * k as f64)).exp() * sine(k as f64 * p);
                }
                s
            }
            Inst::Bass => sine(p) + 0.4 * (-t * 2.0).exp() * sine(2.0 * p) + 0.15 * sine(3.0 * p),
            Inst::Strings => {
                let vibrato = 0.0035 * (t * std::f64::consts::TAU * 5.2).sin();
                let mut s = 0.0;
                for k in 1..=6 {
                    if k as f64 * freq > nyquist_limit {
                        break;
                    }
                    s += sine(k as f64 * (p + vibrato)) / k as f64;
                }
                s * 0.75
            }
            Inst::Brass => {
                let mut s = 0.0;
                for k in 1..=8 {
                    if k as f64 * freq > nyquist_limit {
                        break;
                    }
                    let brightness = (-t * 0.7 * (k as f64 - 1.0)).exp();
                    s += sine(k as f64 * p) / k as f64 * brightness;
                }
                s
            }
            Inst::Reed => sine(p) + 0.42 * sine(3.0 * p) + 0.22 * sine(5.0 * p) + 0.18 * sine(2.0 * p),
            Inst::Flute => sine(p) + 0.22 * sine(2.0 * p) + 0.07 * sine(3.0 * p) + 0.035 * noise,
            Inst::Synth => {
                let mut s = 0.0;
                for k in 1..=4 {
                    let harmonic = 2 * k - 1;
                    if harmonic as f64 * freq > nyquist_limit {
                        break;
                    }
                    s += sine(harmonic as f64 * p) / harmonic as f64;
                }
                s
            }
            Inst::Drums => 0.0,
        };
        buf[idx] += (wave * env * amp) as f32;
        phase += inc;
        if phase >= 1.0 {
            phase -= phase.floor();
        }
        t += dt;
    }
}

/// Renders MIDI bytes to a complete 16-bit mono WAV file.
pub fn render_wav(midi: &[u8]) -> Result<Vec<u8>, String> {
    let (ppq, events, last_tick) = parse_events(midi)?;
    let notes = collect_notes(ppq, events, last_tick);
    if notes.is_empty() {
        return Err("The MIDI file contains no notes".into());
    }
    let last_end = notes
        .iter()
        .map(|n| n.start_s + n.dur_s)
        .fold(0.0f64, f64::max)
        .min(MAX_SECONDS);
    let tail = 0.35;
    let total_samples = (((last_end + tail) * SAMPLE_RATE as f64).ceil() as usize).max(1);
    let mut buf = vec![0f32; total_samples + 1];
    for note in &notes {
        let start_i = (note.start_s * SAMPLE_RATE as f64).round() as usize;
        if start_i >= buf.len() {
            continue;
        }
        render_voice(&mut buf, note, start_i);
    }
    // Trim trailing silence, keep a short margin for release tails.
    let mut last_nonzero = 0usize;
    for (i, &v) in buf.iter().enumerate() {
        if v.abs() > 1e-4 {
            last_nonzero = i;
        }
    }
    let margin = (0.05 * SAMPLE_RATE as f64) as usize;
    let used = (last_nonzero + margin).min(buf.len()).max(1);
    let buf = &mut buf[..used];
    // Short fade in/out to avoid clicks at the file edges.
    let fade = ((0.005 * SAMPLE_RATE as f64) as usize).min(buf.len() / 2).max(1);
    for i in 0..fade {
        let g = i as f32 / fade as f32;
        buf[i] *= g;
        let j = buf.len() - 1 - i;
        buf[j] *= g;
    }
    let peak = buf.iter().fold(0.0f32, |acc, v| acc.max(v.abs()));
    if !peak.is_finite() || peak < 1e-5 {
        return Err("Rendered audio is silent".into());
    }
    let scale = 0.9 / peak;
    let data_len = buf.len() * 2;
    let mut out = Vec::with_capacity(44 + data_len);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&((36 + data_len) as u32).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    out.extend_from_slice(&(SAMPLE_RATE * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(data_len as u32).to_le_bytes());
    for &v in buf.iter() {
        let s = (v * scale * 32767.0).clamp(-32768.0, 32767.0) as i16;
        out.extend_from_slice(&s.to_le_bytes());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wav_info(wav: &[u8]) -> (u32, u32, u32, usize) {
        assert_eq!(&wav[..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(&wav[12..16], b"fmt ");
        let channels = u16::from_le_bytes([wav[22], wav[23]]) as u32;
        let rate = u32::from_le_bytes([wav[24], wav[25], wav[26], wav[27]]);
        let bits = u16::from_le_bytes([wav[34], wav[35]]) as u32;
        let data_len = u32::from_le_bytes([wav[40], wav[41], wav[42], wav[43]]) as usize;
        assert_eq!(wav.len(), 44 + data_len);
        (channels, rate, bits, data_len)
    }

    fn synth_xml(xml: &str) -> Result<Vec<u8>, String> {
        let midi = crate::midi::convert(xml)?.bytes;
        render_wav(&midi)
    }

    #[test]
    fn renders_simple_note_to_valid_wav() {
        let xml = r#"<score-partwise><part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions></attributes><direction><direction-type><metronome><beat-unit>quarter</beat-unit><per-minute>120</per-minute></metronome></direction-type></direction><note><pitch><step>C</step><octave>4</octave></pitch><duration>1</duration></note><note><rest/><duration>1</duration></note></measure></part></score-partwise>"#;
        let wav = synth_xml(xml).unwrap();
        let (channels, rate, bits, data_len) = wav_info(&wav);
        assert_eq!((channels, rate, bits), (1, 44_100, 16));
        // Half a second of note plus release tail: > 44_100 bytes, < 1.3 s.
        assert!(data_len > 44_100, "data_len = {data_len}");
        assert!(data_len < 115_000, "data_len = {data_len}");
        // Contains audible samples.
        assert!(wav[44..].chunks_exact(2).any(|c| i16::from_le_bytes([c[0], c[1]]).abs() > 2000));
    }

    #[test]
    fn tempo_changes_duration() {
        let mk = |bpm: u32| {
            format!(
                r#"<score-partwise><part-list><score-part id="P1"><part-name>P</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions></attributes><direction><direction-type><metronome><beat-unit>quarter</beat-unit><per-minute>{bpm}</per-minute></metronome></direction-type></direction><note><pitch><step>A</step><octave>4</octave></pitch><duration>1</duration></note></measure></part></score-partwise>"#
            )
        };
        let slow = synth_xml(&mk(60)).unwrap();
        let fast = synth_xml(&mk(240)).unwrap();
        assert!(slow.len() > fast.len() * 2, "slow={} fast={}", slow.len(), fast.len());
    }

    #[test]
    fn rejects_bad_midi() {
        assert!(render_wav(b"not midi").is_err());
        let silent: [u8; 26] = [
            b'M', b'T', b'h', b'd', 0, 0, 0, 6, 0, 0, 0, 1, 0, 0x60, b'M', b'T', b'r', b'k', 0, 0, 0, 4, 0, 0xFF, 0x2F, 0,
        ];
        let err = render_wav(&silent).unwrap_err();
        assert!(err.contains("no notes"));
    }

    #[test]
    fn renders_every_instrument_family() {
        // One part per family; percussion via unpitched notes.
        let families = [
            ("Piano", 1), ("Bell", 10), ("Organ", 17), ("Guitar", 25), ("Bass", 33),
            ("Strings", 41), ("Brass", 57), ("Reed", 65), ("Flute", 73), ("Synth", 81),
        ];
        let mut list = String::from("<part-list><score-part id=\"D\"><part-name>Drums</part-name><midi-instrument id=\"D-I1\"><midi-channel>10</midi-channel><midi-program>1</midi-program></midi-instrument></score-part>");
        for (i, (name, _)) in families.iter().enumerate() {
            list.push_str(&format!("<score-part id=\"P{i}\"><part-name>{name}</part-name><midi-instrument id=\"P{i}-I1\"><midi-channel>{}</midi-channel><midi-program>{}</midi-program></midi-instrument></score-part>", i + 1, families[i].1));
        }
        list.push_str("</part-list>");
        let mut parts = String::from("<part id=\"D\"><measure number=\"1\"><attributes><divisions>1</divisions></attributes><note><unpitched><display-step>E</display-step><display-octave>4</display-octave></unpitched><duration>1</duration></note></measure></part>");
        for (i, _) in families.iter().enumerate() {
            let octave = 4 + (i % 2);
            parts.push_str(&format!(
                "<part id=\"P{i}\"><measure number=\"1\"><attributes><divisions>1</divisions></attributes>\
                 <note><pitch><step>C</step><octave>{octave}</octave></pitch><duration>1</duration></note>\
                 <note><chord/><pitch><step>E</step><octave>{octave}</octave></pitch><duration>1</duration></note>\
                 <note><chord/><pitch><step>G</step><octave>{octave}</octave></pitch><duration>1</duration></note>\
                 </measure></part>"
            ));
        }
        let xml = format!("<score-partwise>{list}{parts}</score-partwise>");
        let converted = crate::midi::convert(&xml).unwrap();
        // 10 chords of 3 notes + 1 drum hit = 31 sounding notes on 11 tracks.
        assert_eq!(converted.notes, 31);
        assert_eq!(converted.tracks, 12);
        let wav = render_wav(&converted.bytes).unwrap();
        let (_, _, _, data_len) = wav_info(&wav);
        assert!(data_len > 40_000, "data_len = {data_len}");
    }
}
