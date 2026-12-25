use roxmltree::{Document, Node, ParsingOptions};
type Result<T> = std::result::Result<T, String>;
fn attr(raw: &str, name: &str, value: &str) -> String {
    let needle = format!("{name}=");
    let Some(i) = raw.find(&needle) else { return raw.to_owned() };
    let q = i + needle.len();
    let Some(quote) = raw.as_bytes().get(q) else { return raw.to_owned() };
    let Some(end) = raw[q+1..].find(*quote as char) else { return raw.to_owned() };
    let mut s = raw.to_owned(); s.replace_range(q+1..q+1+end, value); s
}
fn text_value<'a>(n: Node<'a, '_>, tag: &str) -> Option<&'a str> {
    n.children().find(|c| c.has_tag_name(tag)).and_then(|c| c.text()).map(str::trim)
}
pub fn prepare(xml: &str, default_bpm: u32, override_bpm: Option<u32>, semitones: i32) -> Result<String> {
    let doc = Document::parse_with_options(xml, ParsingOptions { allow_dtd: true, ..Default::default() }).map_err(|e| e.to_string())?;
    let mut edits: Vec<(std::ops::Range<usize>, String)> = Vec::new();
    let has_tempo = doc.descendants().any(|n| (n.has_tag_name("sound") && n.attribute("tempo").and_then(|v| v.parse::<f64>().ok()).is_some())
        || n.has_tag_name("metronome"));
    for n in doc.descendants().filter(|n| n.is_element()) {
        let raw = &xml[n.range()];
        if let Some(bpm) = override_bpm {
            if n.has_tag_name("sound") && n.attribute("tempo").is_some() {
                edits.push((n.range(), attr(raw, "tempo", &bpm.to_string())));
            } else if n.has_tag_name("metronome") {
                edits.push((n.range(), format!("<metronome><beat-unit>quarter</beat-unit><per-minute>{bpm}</per-minute></metronome>")));
            }
        }
        if semitones != 0 && n.has_tag_name("pitch") {
            let step = match text_value(n, "step") { Some("C")=>0,Some("D")=>2,Some("E")=>4,Some("F")=>5,
                Some("G")=>7,Some("A")=>9,Some("B")=>11,_=>return Err("Missing pitch step".into()) };
            let alter = text_value(n, "alter").unwrap_or("0").parse::<i32>().map_err(|_| "Microtones cannot be transposed")?;
            let octave = text_value(n, "octave").ok_or("Missing octave")?.parse::<i32>().map_err(|_| "Invalid octave")?;
            let key = (octave + 1) * 12 + step + alter + semitones;
            if !(0..=127).contains(&key) { return Err("Transposition is outside the MIDI range".into()); }
            let names = ["C","C","D","D","E","F","F","G","G","A","A","B"];
            let sharp = [false,true,false,true,false,false,true,false,true,false,true,false];
            let pc = (key % 12) as usize;
            let a = if sharp[pc] { "<alter>1</alter>" } else { "" };
            edits.push((n.range(), format!("<pitch><step>{}</step>{a}<octave>{}</octave></pitch>", names[pc], key/12-1)));
        }
        if semitones != 0 && n.has_tag_name("fifths") {
            if let Some(f) = n.text().and_then(|s| s.trim().parse::<i32>().ok()) {
                let target = (f * 7 + semitones).rem_euclid(12);
                let next = (-7i32..=7).filter(|x| (x * 7).rem_euclid(12) == target)
                    .min_by_key(|x| (x.abs(), if f < 0 { *x } else { -*x })).unwrap_or(0);
                edits.push((n.range(), format!("<fifths>{next}</fifths>")));
            }
        }
    }
    if !has_tempo {
        let measure = doc.descendants().find(|n| n.has_tag_name("measure")).ok_or("Missing measure")?;
        let start = measure.range().start;
        let end = start + xml[start..].find('>').ok_or("Invalid measure")? + 1;
        let bpm = override_bpm.unwrap_or(default_bpm);
        edits.push((end..end, format!("<direction placement=\"above\"><direction-type><metronome><beat-unit>quarter</beat-unit><per-minute>{bpm}</per-minute></metronome></direction-type><sound tempo=\"{bpm}\"/></direction>")));
    }
    edits.sort_by(|a,b| b.0.start.cmp(&a.0.start));
    let mut result = xml.to_owned();
    for (range, value) in edits { result.replace_range(range, &value); }
    Ok(result)
}
#[cfg(test)]
mod tests {
    use super::*;
    const XML: &str = "<score-partwise><part id=\"P1\"><measure number=\"1\"><note><pitch><step>C</step><octave>4</octave></pitch><duration>1</duration></note></measure></part></score-partwise>";
    #[test] fn default_and_transpose() {
        let s = prepare(XML, 93, None, 2).unwrap();
        assert!(s.contains("tempo=\"93\"")); assert!(s.contains("<step>D</step>"));
    }
    #[test] fn override_existing() {
        let s = XML.replace("<note>", "<direction><direction-type><metronome><beat-unit>quarter</beat-unit><per-minute>80</per-minute></metronome></direction-type><sound tempo=\"80\"/></direction><note>");
        let out = prepare(&s, 120, Some(144), 0).unwrap();
        assert!(out.contains("tempo=\"144\"")); assert!(out.contains("<per-minute>144</per-minute>"));
    }
}
