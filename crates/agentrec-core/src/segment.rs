use crate::model::{Ms, Segment, Word};

pub const SEGMENT_GAP_MS: Ms = 500;

/// Groups consecutive words into segments, breaking on a track or speaker change, a gap of
/// at least `max_gap_ms`, or a gap of 250 ms after sentence-ending punctuation.
/// `words` must be sorted by `start_ms`.
pub fn build_segments(words: &[Word], max_gap_ms: Ms) -> Vec<Segment> {
    let mut out: Vec<Segment> = vec![];
    for (i, w) in words.iter().enumerate() {
        let joins = i > 0 && {
            let p = &words[i - 1];
            let gap = w.start_ms.saturating_sub(p.end_ms);
            let sentence_end = p.text.ends_with(['.', '?', '!']);
            p.track == w.track && p.speaker == w.speaker && gap < max_gap_ms && !(sentence_end && gap >= 250)
        };
        match out.last_mut() {
            Some(s) if joins => {
                s.end_ms = s.end_ms.max(w.end_ms);
                s.text.push(' ');
                s.text.push_str(&w.text);
                if let Some(r) = &mut s.words {
                    r[1] = i as u32;
                }
            }
            _ => out.push(Segment {
                start_ms: w.start_ms,
                end_ms: w.end_ms,
                track: w.track,
                speaker: w.speaker.clone(),
                text: w.text.clone(),
                words: Some([i as u32, i as u32]),
            }),
        }
    }
    out
}
