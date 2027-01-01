//! MusicXML helpers: reading, preparing (tempo/transposition), merging
//! recognized pages and writing compressed MXL archives.

use roxmltree::{Document, Node, ParsingOptions};
use std::fs;
use std::io::{Read, Write};
use std::path::Path;

type Result<T> = std::result::Result<T, String>;

fn parse_xml(xml: &str) -> Result<Document<'_>> {
    Document::parse_with_options(xml, ParsingOptions { allow_dtd: true, ..Default::default() })
        .map_err(|e| format!("Invalid MusicXML: {e}"))
}

fn text_value<'a>(n: Node<'a, '_>, tag: &str) -> Option<&'a str> {
    n.children()
        .find(|c| c.has_tag_name(tag))
        .and_then(|c| c.text())
        .map(str::trim)
}

/// Decodes UTF-8 (with or without BOM) or UTF-16 text files.
fn decode_text(bytes: &[u8]) -> Result<String> {
    if bytes.starts_with(&[0xFF, 0xFE]) {
        let units: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        return String::from_utf16(&units).map_err(|e| format!("Invalid UTF-16 text: {e}"));
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        let units: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .collect();
        return String::from_utf16(&units).map_err(|e| format!("Invalid UTF-16 text: {e}"));
    }
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    Ok(String::from_utf8_lossy(bytes).into_owned())
}

/// Reads a MusicXML file or the score inside a compressed .mxl archive.
pub fn read_score(path: &Path) -> Result<String> {
    let is_mxl = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("mxl"));
    if !is_mxl {
        let bytes = fs::read(path).map_err(|e| format!("Cannot read '{}': {e}", path.display()))?;
        if bytes.len() > 128 * 1024 * 1024 {
            return Err("MusicXML file is too large (limit 128 MB)".into());
        }
        return decode_text(&bytes);
    }
    let file = fs::File::open(path).map_err(|e| format!("Cannot open '{}': {e}", path.display()))?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| format!("Invalid MXL archive: {e}"))?;
    let mut names: Vec<String> = zip.file_names().map(str::to_string).collect();
    names.sort();
    let mut root_path: Option<String> = None;
    if let Ok(mut container) = zip.by_name("META-INF/container.xml") {
        let mut text = String::new();
        container
            .by_ref()
            .take(1 << 20)
            .read_to_string(&mut text)
            .map_err(|e| format!("Invalid container.xml in MXL: {e}"))?;
        if let Ok(doc) = Document::parse(&text) {
            root_path = doc
                .descendants()
                .find(|n| n.has_tag_name("rootfile"))
                .and_then(|n| n.attribute("full-path"))
                .map(str::to_string);
        }
    }
    let target = root_path
        .filter(|p| names.iter().any(|n| n == p))
        .or_else(|| {
            names
                .iter()
                .find(|n| {
                    let l = n.to_ascii_lowercase();
                    (l.ends_with(".musicxml") || l.ends_with(".xml")) && !l.starts_with("meta-inf/")
                })
                .cloned()
        })
        .ok_or_else(|| "The MXL archive contains no MusicXML score".to_string())?;
    let mut entry = zip.by_name(&target).map_err(|e| format!("Missing '{target}' in MXL: {e}"))?;
    let mut bytes = Vec::new();
    entry
        .by_ref()
        .take(64 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("Cannot read '{target}' from MXL: {e}"))?;
    if bytes.len() > 64 * 1024 * 1024 {
        return Err("Score inside MXL is too large (limit 64 MB)".into());
    }
    decode_text(&bytes)
}

/// Writes a spec-compliant compressed MusicXML archive.
pub fn write_mxl(xml: &str, path: &Path) -> Result<()> {
    use zip::write::SimpleFileOptions;
    let file = fs::File::create(path).map_err(|e| format!("Cannot create '{}': {e}", path.display()))?;
    let mut zip = zip::ZipWriter::new(file);
    let stored = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let deflated = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    zip.start_file("mimetype", stored)
        .map_err(|e| format!("MXL write failed: {e}"))?;
    zip.write_all(b"application/vnd.recordare.musicxml")
        .map_err(|e| format!("MXL write failed: {e}"))?;
    let container = concat!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n",
        "<container><rootfiles>",
        "<rootfile full-path=\"score.musicxml\" media-type=\"application/vnd.recordare.musicxml+xml\"/>",
        "</rootfiles></container>\n"
    );
    zip.start_file("META-INF/container.xml", deflated)
        .map_err(|e| format!("MXL write failed: {e}"))?;
    zip.write_all(container.as_bytes())
        .map_err(|e| format!("MXL write failed: {e}"))?;
    zip.start_file("score.musicxml", deflated)
        .map_err(|e| format!("MXL write failed: {e}"))?;
    zip.write_all(xml.as_bytes()).map_err(|e| format!("MXL write failed: {e}"))?;
    zip.finish().map_err(|e| format!("MXL write failed: {e}"))?;
    Ok(())
}

fn attr(raw: &str, name: &str, value: &str) -> String {
    let needle = format!("{name}=");
    let Some(i) = raw.find(&needle) else {
        return raw.to_owned();
    };
    let q = i + needle.len();
    let Some(&quote) = raw.as_bytes().get(q) else {
        return raw.to_owned();
    };
    let Some(end) = raw[q + 1..].find(quote as char) else {
        return raw.to_owned();
    };
    let mut s = raw.to_owned();
    s.replace_range(q + 1..q + 1 + end, value);
    s
}

fn round_bpm(value: f64, what: &str) -> Result<u32> {
    if !value.is_finite() || !(10.0..=1000.0).contains(&value) {
        return Err(format!("{what} must be between 10 and 1000 BPM"));
    }
    Ok(value.round() as u32)
}

/// Applies playback settings to a MusicXML document without reserializing it:
/// * fixed tempo (`override_bpm`) or a default tempo when the score has none,
/// * pitch and key transposition by `semitones`.
pub fn prepare(
    xml: &str,
    default_bpm: u32,
    override_bpm: Option<u32>,
    semitones: i32,
) -> Result<String> {
    let default_bpm = round_bpm(default_bpm as f64, "Default tempo")?;
    let override_bpm = match override_bpm {
        Some(b) => Some(round_bpm(b as f64, "Fixed tempo")?),
        None => None,
    };
    if !(-24..=24).contains(&semitones) {
        return Err("Transposition must be between -24 and 24 semitones".into());
    }
    let doc = parse_xml(xml)?;
    let root = doc.root_element();
    if !root.has_tag_name("score-partwise") {
        return Err("Expected partwise MusicXML (score-partwise)".into());
    }
    let has_tempo = doc.descendants().any(|n| {
        (n.has_tag_name("sound") && n.attribute("tempo").and_then(|v| v.trim().parse::<f64>().ok()).is_some())
            || n.has_tag_name("metronome")
    });
    // Spell transposed notes for the transposed key: sharps for sharp keys,
    // flats for flat keys. Without a key signature, sharps are used.
    let transposed_fifths: Option<i32> = if semitones != 0 {
        doc.descendants()
            .find(|n| n.has_tag_name("fifths"))
            .and_then(|n| n.text())
            .and_then(|t| t.trim().parse::<i32>().ok())
            .map(|f| {
                let target = (f * 7 + semitones).rem_euclid(12);
                (-7i32..=7)
                    .filter(|x| (x * 7).rem_euclid(12) == target)
                    .min_by_key(|x| (x.abs(), if f < 0 { *x } else { -*x }))
                    .unwrap_or(0)
            })
    } else {
        None
    };
    let use_flats = transposed_fifths.is_some_and(|f| f < 0);
    let mut edits: Vec<(std::ops::Range<usize>, String)> = Vec::new();
    for n in doc.descendants().filter(|n| n.is_element()) {
        if let Some(bpm) = override_bpm {
            if n.has_tag_name("sound") && n.attribute("tempo").is_some() {
                let raw = &xml[n.range()];
                let replaced = attr(raw, "tempo", &bpm.to_string());
                if replaced != raw {
                    edits.push((n.range(), replaced));
                }
            } else if n.has_tag_name("metronome") {
                edits.push((
                    n.range(),
                    format!("<metronome><beat-unit>quarter</beat-unit><per-minute>{bpm}</per-minute></metronome>"),
                ));
            }
        }
        if semitones != 0 && n.has_tag_name("pitch") {
            let Some(step_text) = text_value(n, "step") else {
                continue;
            };
            let step = match step_text {
                "C" => 0,
                "D" => 2,
                "E" => 4,
                "F" => 5,
                "G" => 7,
                "A" => 9,
                "B" => 11,
                _ => return Err("Missing or invalid pitch step".into()),
            };
            let alter_text = text_value(n, "alter").unwrap_or("0");
            let alter_f: f64 = alter_text
                .parse()
                .map_err(|_| "Microtones cannot be transposed")?;
            if alter_f.fract() != 0.0 {
                return Err("Microtones cannot be transposed".into());
            }
            let alter = alter_f as i32;
            let octave: i32 = text_value(n, "octave")
                .ok_or("Missing octave")?
                .parse()
                .map_err(|_| "Invalid octave")?;
            let key = (octave + 1) * 12 + step + alter + semitones;
            if !(0..=127).contains(&key) {
                return Err("Transposition moves a note outside the MIDI range (0-127)".into());
            }
            let sharp_names = ["C", "C", "D", "D", "E", "F", "F", "G", "G", "A", "A", "B"];
            let flat_names = ["C", "D", "D", "E", "E", "F", "G", "G", "A", "A", "B", "B"];
            let sharp = [false, true, false, true, false, false, true, false, true, false, true, false];
            let flat = [false, true, false, true, false, false, true, false, true, false, true, false];
            let pc = (key % 12) as usize;
            let names = if use_flats { flat_names } else { sharp_names };
            let accidental = if use_flats && flat[pc] {
                "<alter>-1</alter>"
            } else if !use_flats && sharp[pc] {
                "<alter>1</alter>"
            } else {
                ""
            };
            edits.push((
                n.range(),
                format!(
                    "<pitch><step>{}</step>{accidental}<octave>{}</octave></pitch>",
                    names[pc],
                    key / 12 - 1
                ),
            ));
        }
        if semitones != 0 && n.has_tag_name("fifths") {
            if let Some(next) = transposed_fifths {
                edits.push((n.range(), format!("<fifths>{next}</fifths>")));
            }
        }
    }
    if !has_tempo {
        if let Some(measure) = doc.descendants().find(|n| n.has_tag_name("measure")) {
            let start = measure.range().start;
            if let Some(rel_end) = xml[start..].find('>') {
                let insert_at = start + rel_end + 1;
                // Insert after a possible <attributes> block so the direction is
                // a valid child of measure (attribute order does not matter).
                let bpm = override_bpm.unwrap_or(default_bpm);
                edits.push((
                    insert_at..insert_at,
                    format!(
                        "<direction placement=\"above\"><direction-type><metronome><beat-unit>quarter</beat-unit><per-minute>{bpm}</per-minute></metronome></direction-type><sound tempo=\"{bpm}\"/></direction>"
                    ),
                ));
            }
        }
    }
    // Remove any overlapping edits defensively (nested ranges should not occur).
    edits.sort_by(|a, b| b.0.start.cmp(&a.0.start).then(b.0.end.cmp(&a.0.end)));
    let mut result = xml.to_owned();
    let mut floor = usize::MAX;
    for (range, value) in edits {
        if range.end > floor {
            continue;
        }
        floor = range.start;
        result.replace_range(range, &value);
    }
    Ok(result)
}

fn part_names(doc: &Document<'_>) -> Vec<String> {
    doc.descendants()
        .filter(|n| n.has_tag_name("score-part"))
        .map(|n| {
            n.children()
                .find(|c| c.has_tag_name("part-name"))
                .and_then(|c| c.text())
                .unwrap_or("")
                .trim()
                .to_owned()
        })
        .collect()
}

fn renumber(mut measure: String, number: usize) -> String {
    if let Some(end) = measure.find('>') {
        let opening = &measure[..end];
        if let Some(start) = opening.find("number=") {
            let qpos = start + 7;
            if let Some(&q) = opening.as_bytes().get(qpos) {
                if let Some(len) = opening[qpos + 1..].find(q as char) {
                    measure.replace_range(qpos + 1..qpos + 1 + len, &number.to_string());
                }
            }
        }
    }
    measure
}

/// Merges consecutive pages of one score into a single MusicXML document.
/// Returns the merged XML and the number of pages it contains (compatible
/// pages that do not match the dominant part layout are dropped).
pub fn merge(scores: &[String]) -> Result<(String, usize)> {
    if scores.is_empty() {
        return Err("No MusicXML pages to merge".into());
    }
    let mut parsed: Vec<Document<'_>> = Vec::with_capacity(scores.len());
    for xml in scores {
        let doc = parse_xml(xml)?;
        if !doc.root_element().has_tag_name("score-partwise") {
            return Err("Recognized page is not partwise MusicXML".into());
        }
        parsed.push(doc);
    }
    let mut groups: Vec<(Vec<String>, usize, Vec<usize>)> = Vec::new();
    for (i, doc) in parsed.iter().enumerate() {
        let names = part_names(doc);
        let count = doc.root_element().children().filter(|n| n.has_tag_name("part")).count();
        if let Some(group) = groups.iter_mut().find(|g| g.0 == names && g.1 == count) {
            group.2.push(i);
        } else {
            groups.push((names, count, vec![i]));
        }
    }
    let best = groups
        .into_iter()
        .max_by_key(|g| g.2.len())
        .ok_or("No compatible score pages")?;
    let members = best.2;
    let merged_pages = members.len();
    if merged_pages == 1 {
        return Ok((scores[members[0]].clone(), 1));
    }
    if best.1 == 0 {
        return Err("Score pages contain no parts".into());
    }
    let names = part_names(&parsed[members[0]]);
    let parts_by_page: Vec<Vec<Node<'_, '_>>> = members
        .iter()
        .map(|&i| parsed[i].root_element().children().filter(|n| n.has_tag_name("part")).collect())
        .collect();
    if parts_by_page.iter().any(|p| p.len() != parts_by_page[0].len())
        || members.iter().any(|&i| part_names(&parsed[i]) != names)
    {
        return Err("Instrument parts do not match across pages".into());
    }
    let base = members[0];
    let mut result = scores[base].clone();
    // Replace each part's measure list with the concatenation of all pages.
    // Work from the last part backwards so earlier byte ranges stay valid.
    for pi in (0..parts_by_page[0].len()).rev() {
        let first = parts_by_page[0][pi];
        let initial: Vec<_> = first.children().filter(|n| n.has_tag_name("measure")).collect();
        if initial.is_empty() {
            return Err("Missing measures".into());
        }
        let mut replacement = scores[base][first.range().start..initial[0].range().start].to_owned();
        let mut count = 0usize;
        for (di, &page_index) in members.iter().enumerate() {
            for m in parts_by_page[di][pi].children().filter(|n| n.has_tag_name("measure")) {
                count += 1;
                let raw = &scores[page_index][m.range()];
                replacement.push_str(&renumber(raw.to_owned(), count));
                replacement.push('\n');
            }
        }
        replacement.push_str(&scores[base][initial.last().unwrap().range().end..first.range().end]);
        result.replace_range(first.range(), &replacement);
    }
    Ok((result, merged_pages))
}

#[cfg(test)]
mod tests {
    use super::*;

    const XML: &str = r#"<score-partwise><part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list><part id="P1"><measure number="1"><attributes><divisions>1</divisions><key><fifths>2</fifths></key></attributes><note><pitch><step>C</step><octave>4</octave></pitch><duration>1</duration></note></measure></part></score-partwise>"#;

    #[test]
    fn default_tempo_and_transpose() {
        let s = prepare(XML, 93, None, 2).unwrap();
        assert!(s.contains("tempo=\"93\""));
        assert!(s.contains("<per-minute>93</per-minute>"));
        assert!(s.contains("<step>D</step><octave>4</octave>"));
        // D major has 2 sharps: fifths 2 + 2 semitones = 4
        assert!(s.contains("<fifths>4</fifths>"));
    }

    #[test]
    fn override_replaces_existing_tempos() {
        let source = XML.replace(
            "<note>",
            "<direction><direction-type><metronome><beat-unit>quarter</beat-unit><per-minute>80</per-minute></metronome></direction-type><sound tempo=\"80\"/></direction><note>",
        );
        let out = prepare(&source, 120, Some(144), 0).unwrap();
        assert!(out.contains("tempo=\"144\""));
        assert!(out.contains("<per-minute>144</per-minute>"));
        assert!(!out.contains("tempo=\"80\""));
        assert!(!out.contains(">80<"));
    }

    #[test]
    fn override_without_tempo_injects_override() {
        let out = prepare(XML, 120, Some(90), 0).unwrap();
        assert!(out.contains("tempo=\"90\""));
        assert!(!out.contains("tempo=\"120\""));
    }

    #[test]
    fn transpose_down_spells_flat_notes_with_sharps() {
        let out = prepare(XML, 120, None, -1).unwrap();
        assert!(out.contains("<step>B</step><octave>3</octave>"));
        // D major down one semitone is D flat major (5 flats, fifths = -5).
        assert!(out.contains("<fifths>-5</fifths>"));
        // A tritone up from D major is G sharp / A flat: 4 flats is the nearest spelling,
        // so C4 + 6 semitones becomes G flat 4.
        let tritone = prepare(XML, 120, None, 6).unwrap();
        assert!(tritone.contains("<fifths>-4</fifths>"), "{tritone}");
        assert!(tritone.contains("<step>G</step><alter>-1</alter><octave>4</octave>"), "{tritone}");
        // Raising D major (2 sharps) by a whole tone gives E major (4 sharps).
        let up = prepare(XML, 120, None, 2).unwrap();
        assert!(up.contains("<fifths>4</fifths>"));
        assert!(up.contains("<step>D</step><octave>4</octave>"));
        // Without a key signature, sharps are preferred.
        let nokey = prepare(&XML.replace("<key><fifths>2</fifths></key>", ""), 120, None, 1).unwrap();
        assert!(nokey.contains("<step>C</step><alter>1</alter><octave>4</octave>"));
        let low = prepare(&XML.replace("<octave>4</octave>", "<octave>0</octave>"), 120, None, -24);
        assert!(low.is_err());
    }

    #[test]
    fn rejects_bad_inputs() {
        assert!(prepare("<score-timewise/>", 120, None, 0).is_err());
        assert!(prepare(XML, 1, None, 0).is_err());
        assert!(prepare(XML, 120, None, 40).is_err());
        assert!(prepare("not xml", 120, None, 0).is_err());
    }

    #[test]
    fn mxl_roundtrip() {
        let dir = std::env::temp_dir().join(format!("s2m-mxl-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("score.mxl");
        write_mxl(XML, &path).unwrap();
        let read = read_score(&path).unwrap();
        assert_eq!(read, XML);
        // Container must point at the score entry.
        let file = std::fs::File::open(&path).unwrap();
        let mut zip = zip::ZipArchive::new(file).unwrap();
        assert!(zip.by_name("META-INF/container.xml").is_ok());
        assert!(zip.by_name("score.musicxml").is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn page(measures: &str) -> String {
        format!(
            r#"<score-partwise><part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list><part id="P1">{measures}</part></score-partwise>"#
        )
    }

    #[test]
    fn merge_concatenates_measures_in_order() {
        let a = page(r#"<measure number="1"><note><rest/><duration>1</duration></note></measure>"#);
        let b = page(r#"<measure number="7"><note><pitch><step>G</step><octave>4</octave></pitch><duration>1</duration></note></measure><measure number="8"><note><rest/><duration>1</duration></note></measure>"#);
        let (merged, pages) = merge(&[a, b]).unwrap();
        assert_eq!(pages, 2);
        assert!(merged.contains(r#"<measure number="1">"#));
        assert!(merged.contains(r#"<measure number="2">"#));
        assert!(merged.contains(r#"<measure number="3">"#));
        assert!(!merged.contains(r#"number="7""#));
        assert!(merged.matches("<measure ").count() == 3);
        let (single, n) = merge(&[merged.clone()]).unwrap();
        assert_eq!(n, 1);
        assert_eq!(single, merged);
    }

    #[test]
    fn merge_prefers_dominant_layout_and_reports_count() {
        let a = page(r#"<measure number="1"><note><rest/><duration>1</duration></note></measure>"#);
        let odd = r#"<score-partwise><part-list><score-part id="P1"><part-name>Flute</part-name></score-part></part-list><part id="P1"><measure number="1"><note><rest/><duration>1</duration></note></measure></part><part id="P2"><measure number="1"><note><rest/><duration>1</duration></note></measure></part></score-partwise>"#.to_string();
        let (merged, pages) = merge(&[odd, a.clone(), a]).unwrap();
        assert_eq!(pages, 2);
        assert!(merged.matches("<measure ").count() == 2);
        assert!(merge(&[]).is_err());
        assert!(merge(&["<score-timewise/>".to_string()]).is_err());
    }
}
