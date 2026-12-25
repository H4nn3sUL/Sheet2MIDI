use roxmltree::{Document, Node, ParsingOptions};
type Result<T> = std::result::Result<T, String>;
const PPQ: u32 = 480;
fn child<'a, 'i>(n: Node<'a, 'i>, tag: &str) -> Option<Node<'a, 'i>> {
    n.children().find(|c| c.has_tag_name(tag))
}
fn value<'a, 'i>(n: Node<'a, 'i>, tag: &str) -> Option<&'a str> {
    child(n, tag).and_then(|c| c.text()).map(str::trim)
}
fn number(n: Node, tag: &str) -> Result<u32> {
    value(n, tag).ok_or_else(|| format!("Missing {tag}"))?.parse().map_err(|_| format!("Invalid {tag}"))
}
fn varlen(mut n: u32, out: &mut Vec<u8>) {
    let mut b = [0u8; 5]; let mut i = 4;
    b[i] = (n & 127) as u8; n >>= 7;
    while n > 0 { i -= 1; b[i] = ((n & 127) | 128) as u8; n >>= 7; }
    out.extend_from_slice(&b[i..]);
}
#[derive(Clone)]
struct Event { tick: u32, order: u8, bytes: Vec<u8> }
fn track(mut events: Vec<Event>, end: u32) -> Vec<u8> {
    events.sort_by_key(|e| (e.tick, e.order));
    let mut data = Vec::new(); let mut last = 0;
    for e in events { varlen(e.tick - last, &mut data); data.extend(e.bytes); last = e.tick; }
    varlen(end.saturating_sub(last), &mut data); data.extend([0xff, 0x2f, 0]);
    let mut out = b"MTrk".to_vec(); out.extend((data.len() as u32).to_be_bytes()); out.extend(data); out
}
fn ticks(n: u32, divisions: u32) -> Result<u32> {
    if divisions == 0 { return Err("Divisions ist null".into()); }
    u32::try_from((n as u64 * PPQ as u64 + divisions as u64 / 2) / divisions as u64)
        .map_err(|_| "Duration is too large".into())
}
pub fn convert(xml: &str) -> Result<Vec<u8>> {
    let doc = Document::parse_with_options(xml, ParsingOptions { allow_dtd: true, ..Default::default() })
        .map_err(|e| e.to_string())?;
    let root = doc.root_element();
    if !root.has_tag_name("score-partwise") { return Err("Expected partwise MusicXML".into()); }
    let unsupported = ["repeat","ending","tie","tied","grace","unpitched","ornaments","technical",
        "transpose","articulations","fermata","arpeggiate","segno","coda","octave-shift","time-modification",
        "cue","slur","glissando","slide","play","swing"];
    if root.descendants().any(|n| n.is_element() && unsupported.iter().any(|t| n.has_tag_name(*t))) {
        return Err("Complex notation requires MuseScore".into());
    }
    if root.descendants().any(|n| (n.has_tag_name("note") && n.attribute("dynamics").is_some()) ||
        (n.has_tag_name("sound") && n.attributes().any(|a| a.name() != "tempo"))) {
        return Err("Playback instructions require MuseScore".into());
    }
    let list = child(root, "part-list").ok_or("Missing part list")?;
    let parts: Vec<_> = root.children().filter(|n| n.has_tag_name("part")).collect();
    if parts.is_empty() || parts.len() > 15 { return Err("Unsupported number of parts".into()); }
    let mut all: Vec<Vec<Vec<Event>>> = Vec::new();
    let mut lengths: Vec<u32> = Vec::new();
    let mut tempos: Vec<Vec<Event>> = Vec::new();
    let mut programs = Vec::new();
    let mut note_count = 0usize;
    for (part_index, part) in parts.iter().enumerate() {
        let channel = if part_index >= 9 { part_index + 1 } else { part_index } as u8;
        let id = part.attribute("id").unwrap_or("");
        let info = list.children().find(|n| n.has_tag_name("score-part") && n.attribute("id") == Some(id));
        let program = info.and_then(|n| n.descendants().find(|c| c.has_tag_name("midi-program")))
            .and_then(|n| n.text()).and_then(|s| s.trim().parse::<u8>().ok()).unwrap_or(1);
        programs.push((channel, program.saturating_sub(1).min(127)));
        let mut measures = Vec::new(); let mut divisions = 1u32;
        for (mi, measure) in part.children().filter(|n| n.has_tag_name("measure")).enumerate() {
            if lengths.len() <= mi { lengths.push(0); tempos.push(Vec::new()); }
            let mut cursor = 0u32; let mut max = 0u32; let mut previous = 0u32;
            let mut events = Vec::new();
            for item in measure.children().filter(|n| n.is_element()) {
                match item.tag_name().name() {
                    "attributes" => if child(item, "divisions").is_some() { divisions = number(item, "divisions")?; },
                    "backup" => cursor = cursor.checked_sub(ticks(number(item, "duration")?, divisions)?)
                        .ok_or("Invalid backup")?,
                    "forward" => { cursor = cursor.checked_add(ticks(number(item, "duration")?, divisions)?).ok_or("Duration is too large")?; max = max.max(cursor); },
                    "direction" => {
                        if item.descendants().any(|n| n.has_tag_name("dynamics")) { return Err("Dynamics require MuseScore".into()); }
                        if child(item, "offset").is_some() { return Err("Tempo offsets require MuseScore".into()); }
                        let sound = item.descendants().find(|n| n.has_tag_name("sound")).and_then(|n| n.attribute("tempo"));
                        let metro = item.descendants().find(|n| n.has_tag_name("metronome"));
                        let bpm = if let Some(s) = sound { Some(s) } else if let Some(m) = metro {
                            if value(m, "beat-unit") != Some("quarter") { return Err("Tempo units require MuseScore".into()); }
                            value(m, "per-minute")
                        } else { None };
                        if let Some(s) = bpm {
                            let b: f64 = s.parse().map_err(|_| "Invalid tempo")?;
                            if !b.is_finite() || !(4.0..=1000.0).contains(&b) { return Err("Tempo is out of range".into()); }
                            let v = (60_000_000.0 / b).round() as u32;
                            tempos[mi].push(Event { tick: cursor, order: 0, bytes: vec![0xff,0x51,3,(v>>16) as u8,(v>>8) as u8,v as u8] });
                        }
                    },
                    "note" => {
                        let duration = ticks(number(item, "duration")?, divisions)?;
                        if duration == 0 { return Err("Note duration is zero".into()); }
                        let chord = child(item, "chord").is_some();
                        let start = if chord { previous } else { cursor };
                        if !chord { previous = cursor; cursor = cursor.checked_add(duration).ok_or("Duration is too large")?; }
                        max = max.max(start.checked_add(duration).ok_or("Duration is too large")?).max(cursor);
                        if child(item, "rest").is_some() { continue; }
                        let pitch = child(item, "pitch").ok_or("Missing pitch")?;
                        let step = match value(pitch, "step") { Some("C")=>0,Some("D")=>2,Some("E")=>4,
                            Some("F")=>5,Some("G")=>7,Some("A")=>9,Some("B")=>11,_=>return Err("Invalid pitch step".into()) };
                        let octave: i32 = value(pitch, "octave").ok_or("Missing octave")?.parse().map_err(|_| "Invalid octave")?;
                        let alter: i32 = value(pitch, "alter").unwrap_or("0").parse().map_err(|_| "Microtones require MuseScore")?;
                        let key = (octave + 1) * 12 + step + alter;
                        if !(0..=127).contains(&key) { return Err("Pitch is outside the MIDI range".into()); }
                        events.push(Event { tick: start, order: 2, bytes: vec![0x90 | channel, key as u8, 80] });
                        events.push(Event { tick: start + duration, order: 1, bytes: vec![0x80 | channel, key as u8, 0] });
                        note_count += 1;
                    },
                    _ => {}
                }
            }
            lengths[mi] = lengths[mi].max(max); measures.push(events);
        }
        all.push(measures);
    }
    if note_count == 0 { return Err("No notes".into()); }
    let mut offsets = vec![0u32]; let mut total = 0u32;
    for len in &lengths { total = total.checked_add(*len).ok_or("Partitur zu lang")?; offsets.push(total); }
    let mut tempo_events = vec![Event { tick: 0, order: 0, bytes: vec![0xff,0x51,3,7,0xa1,0x20] }];
    for (i, events) in tempos.into_iter().enumerate() {
        for mut e in events { e.tick += offsets[i]; tempo_events.push(e); }
    }
    let mut out = b"MThd".to_vec(); out.extend(6u32.to_be_bytes()); out.extend(1u16.to_be_bytes());
    out.extend(((parts.len()+1) as u16).to_be_bytes()); out.extend((PPQ as u16).to_be_bytes());
    out.extend(track(tempo_events, total));
    for (pi, measures) in all.into_iter().enumerate() {
        let (ch, program) = programs[pi];
        let mut events = vec![Event { tick: 0, order: 0, bytes: vec![0xc0 | ch, program] }];
        for (mi, list) in measures.into_iter().enumerate() {
            for mut e in list { e.tick += offsets[mi]; events.push(e); }
        }
        out.extend(track(events, total));
    }
    Ok(out)
}
#[cfg(test)]
mod tests {
    use super::*;
    const XML: &str = r#"<score-partwise><part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions></attributes><note><pitch><step>C</step><octave>4</octave></pitch><duration>1</duration></note></measure></part></score-partwise>"#;
    #[test] fn simple_note() {
        let b = convert(XML).unwrap(); assert_eq!(&b[..4], b"MThd");
        assert!(b.windows(3).any(|w| w == [0x90,60,80]));
        assert!(b.windows(3).any(|w| w == [0x80,60,0]));
    }
    #[test] fn complex_goes_to_fallback() {
        assert!(convert(&XML.replace("</measure>", "<barline><repeat direction=\"backward\"/></barline></measure>")).is_err());
    }
}
