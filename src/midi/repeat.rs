//! Repeat signs and volta endings: expansion into a linear measure order.

use roxmltree::Node;

const MAX_OUT: usize = 50_000;
const MAX_STEPS: usize = 500_000;

#[derive(Clone, Debug, Default)]
pub struct RepeatInfo {
    pub forward: Vec<bool>,
    pub backward: Vec<Option<u32>>,
    pub ending_at: Vec<Option<Vec<u32>>>,
    pub ending_end: Vec<Option<usize>>,
}

fn parse_ending_numbers(text: &str) -> Vec<u32> {
    let mut v: Vec<u32> = text
        .split(|c: char| !c.is_ascii_digit())
        .filter(|s| !s.is_empty())
        .filter_map(|s| s.parse::<u32>().ok())
        .collect();
    if v.is_empty() {
        v.push(1);
    }
    v
}

/// Collects repeat barlines and ending brackets of one part.
/// Returns the info and whether any repeat or ending marker was present.
pub fn collect_repeat_info(part_node: Node<'_, '_>, measure_count: usize) -> (RepeatInfo, bool) {
    let n = measure_count;
    let mut forward = vec![false; n];
    let mut backward: Vec<Option<u32>> = vec![None; n];
    let mut ranges: Vec<(usize, usize, Vec<u32>)> = Vec::new();
    let mut open: Option<(usize, Vec<u32>)> = None;
    let mut any = false;
    for (mi, measure) in part_node
        .children()
        .filter(|c| c.has_tag_name("measure"))
        .take(n)
        .enumerate()
    {
        for bar in measure.children().filter(|c| c.has_tag_name("barline")) {
            for el in bar.children().filter(|c| c.is_element()) {
                if el.has_tag_name("repeat") {
                    match el.attribute("direction") {
                        Some("forward") => {
                            forward[mi] = true;
                            any = true;
                        }
                        Some("backward") => {
                            let times = el
                                .attribute("times")
                                .and_then(|t| t.trim().parse::<u32>().ok())
                                .unwrap_or(2)
                                .max(1);
                            backward[mi] = Some(times);
                            any = true;
                        }
                        _ => {}
                    }
                } else if el.has_tag_name("ending") {
                    match el.attribute("type") {
                        Some("start") => {
                            if let Some((s, nums)) = open.take() {
                                ranges.push((s, mi.saturating_sub(1), nums));
                            }
                            open = Some((
                                mi,
                                parse_ending_numbers(el.attribute("number").unwrap_or("1")),
                            ));
                            any = true;
                        }
                        Some("stop") | Some("discontinue") => {
                            if let Some((s, nums)) = open.take() {
                                ranges.push((s, mi, nums));
                                any = true;
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    }
    if let Some((s, nums)) = open.take() {
        ranges.push((s, n.saturating_sub(1), nums));
        any = true;
    }
    let mut ending_at: Vec<Option<Vec<u32>>> = vec![None; n];
    let mut ending_end: Vec<Option<usize>> = vec![None; n];
    for (s, e, nums) in ranges {
        if n == 0 || s >= n || s > e {
            continue;
        }
        let e = e.min(n - 1);
        for m in s..=e {
            ending_at[m] = Some(nums.clone());
            ending_end[m] = Some(e);
        }
    }
    (RepeatInfo { forward, backward, ending_at, ending_end }, any)
}

struct Active {
    start: usize,
    plays: u32,
    count: u32,
    back: Option<usize>,
}

/// Expands repeats and endings into the order in which measures are played.
pub fn expand_measures(info: &RepeatInfo) -> Result<Vec<usize>, String> {
    let n = info.forward.len();
    if n == 0 {
        return Err("Score contains no measures".into());
    }
    let mut out: Vec<usize> = Vec::with_capacity(n);
    let mut active: Vec<Active> = Vec::new();
    let mut i = 0usize;
    let mut steps = 0usize;
    while i < n {
        steps += 1;
        if steps > MAX_STEPS || out.len() > MAX_OUT {
            return Err("Repeat structure is too complex or endless".into());
        }
        if let Some(nums) = &info.ending_at[i] {
            let pass = active.last().map(|a| a.count).unwrap_or(1);
            if !nums.contains(&pass) {
                // Skip the whole ending bracket, not just this measure.
                i = info.ending_end[i].unwrap_or(i) + 1;
                continue;
            }
        } else {
            // Completed sections stay active through their alternative ending,
            // and are closed as soon as a normal measure follows.
            while let Some(top) = active.last() {
                if top.back.is_some_and(|b| i > b) {
                    active.pop();
                } else {
                    break;
                }
            }
        }
        if i >= n {
            break;
        }
        if info.forward[i] {
            let already_open = active
                .last()
                .is_some_and(|a| a.start == i && (a.back.is_none() || i <= a.back.unwrap_or(usize::MAX)));
            if !already_open {
                active.push(Active { start: i, plays: 2, count: 1, back: None });
            }
        }
        out.push(i);
        if let Some(times) = info.backward[i] {
            let times = times.max(2);
            let mut attached = false;
            if let Some(top) = active.last_mut() {
                if top.back.is_none() && top.start <= i {
                    top.back = Some(i);
                    top.plays = times;
                    attached = true;
                } else if top.back == Some(i) {
                    attached = true;
                }
            }
            if !attached {
                // Backward repeat without a forward repeat: repeat from the start.
                active.push(Active { start: 0, plays: times, count: 1, back: Some(i) });
            }
            if let Some(top) = active.last_mut() {
                if top.count < top.plays {
                    top.count += 1;
                    i = top.start;
                    continue;
                }
                active.pop();
            }
            i += 1;
            continue;
        }
        i += 1;
    }
    if out.is_empty() {
        return Err("Score contains no playable measures".into());
    }
    Ok(out)
}

/// Order for scores without repeats (identity), avoiding simulation overhead.
pub fn identity(n: usize) -> Vec<usize> {
    (0..n).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(n: usize) -> RepeatInfo {
        RepeatInfo {
            forward: vec![false; n],
            backward: vec![None; n],
            ending_at: vec![None; n],
            ending_end: vec![None; n],
        }
    }

    #[test]
    fn plain_score_is_identity() {
        let info = plain(4);
        assert_eq!(expand_measures(&info).unwrap(), vec![0, 1, 2, 3]);
    }

    #[test]
    fn simple_repeat_plays_twice() {
        let mut info = plain(4);
        info.forward[0] = true;
        info.backward[2] = Some(2);
        assert_eq!(expand_measures(&info).unwrap(), vec![0, 1, 2, 0, 1, 2, 3]);
    }

    #[test]
    fn repeat_times_three() {
        let mut info = plain(3);
        info.forward[1] = true;
        info.backward[1] = Some(3);
        assert_eq!(expand_measures(&info).unwrap(), vec![0, 1, 1, 1, 2]);
    }

    #[test]
    fn implicit_repeat_from_start() {
        let mut info = plain(3);
        info.backward[1] = Some(2);
        assert_eq!(expand_measures(&info).unwrap(), vec![0, 1, 0, 1, 2]);
    }

    #[test]
    fn volta_first_and_second_ending() {
        // 0 forward | 1 | 2,3 ending 1 (backward at 3) | 4,5 ending 2 | 6
        let mut info = plain(7);
        info.forward[0] = true;
        info.backward[3] = Some(2);
        for m in [2, 3] {
            info.ending_at[m] = Some(vec![1]);
            info.ending_end[m] = Some(3);
        }
        for m in [4, 5] {
            info.ending_at[m] = Some(vec![2]);
            info.ending_end[m] = Some(5);
        }
        assert_eq!(expand_measures(&info).unwrap(), vec![0, 1, 2, 3, 0, 1, 4, 5, 6]);
    }

    #[test]
    fn volta_with_three_playings() {
        // repeat 3 times: ending 1, ending 2, ending 3
        let mut info = plain(6);
        info.forward[0] = true;
        info.backward[1] = Some(3);
        for m in [1] {
            info.ending_at[m] = Some(vec![1, 2]);
            info.ending_end[m] = Some(1);
        }
        for m in [2] {
            info.ending_at[m] = Some(vec![3]);
            info.ending_end[m] = Some(2);
        }
        assert_eq!(expand_measures(&info).unwrap(), vec![0, 1, 0, 1, 0, 2, 3, 4, 5]);
    }

    #[test]
    fn nested_repeats() {
        // A(0) [ B(1) forward | 2 backward ] [ 3 forward | 4 backward ] C(5)
        let mut info = plain(6);
        info.forward[1] = true;
        info.backward[2] = Some(2);
        info.forward[3] = true;
        info.backward[4] = Some(2);
        assert_eq!(expand_measures(&info).unwrap(), vec![0, 1, 2, 1, 2, 3, 4, 3, 4, 5]);
    }

    #[test]
    fn complex_nesting_terminates() {
        let mut info = plain(5);
        info.forward[0] = true;
        info.forward[1] = true;
        info.backward[3] = Some(3);
        info.backward[4] = Some(2);
        let out = expand_measures(&info).unwrap();
        assert!(out.len() <= 50_000);
        assert_eq!(*out.last().unwrap(), 4);
    }

    #[test]
    fn collects_markers_from_xml() {
        use roxmltree::Document;
        // |: m1 | [1. m2 :|] [2. m3] | m4 |  -> m1 m2 m1 m3 m4
        let xml = r#"<score-partwise><part-list><score-part id="P1"><part-name>X</part-name></score-part></part-list><part id="P1">
        <measure number="1"><barline location="left"><repeat direction="forward"/></barline></measure>
        <measure number="2"><barline location="left"><ending number="1" type="start"/></barline><barline location="right"><ending number="1" type="stop"/><repeat direction="backward" times="2"/></barline></measure>
        <measure number="3"><barline location="left"><ending number="2" type="start"/></barline><barline location="right"><ending number="2" type="stop"/></barline></measure>
        <measure number="4"/></part></score-partwise>"#;
        let doc = Document::parse(xml).unwrap();
        let part = doc.descendants().find(|n| n.has_tag_name("part")).unwrap();
        let (info, any) = collect_repeat_info(part, 4);
        assert!(any);
        assert!(info.forward[0]);
        assert_eq!(info.backward[1], Some(2));
        assert_eq!(info.ending_at[0], None);
        assert_eq!(info.ending_at[1], Some(vec![1]));
        assert_eq!(info.ending_at[2], Some(vec![2]));
        assert_eq!(info.ending_end[2], Some(2));
        assert_eq!(info.ending_at[3], None);
        assert_eq!(expand_measures(&info).unwrap(), vec![0, 1, 0, 2, 3]);
    }
}
