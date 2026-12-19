use std::collections::HashMap;

use crate::import::Cue;
use crate::model::{Confidence, TrackId, Word};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Alignment {
    /// Add to an imported cue time to get bundle time.
    pub offset_ms: i64,
    pub matched_words: u32,
    pub total_words: u32,
    pub confidence: Confidence,
}

pub const SEARCH_MS: i64 = 120_000;
pub const COARSE_STEP_MS: i64 = 100;
pub const FINE_STEP_MS: i64 = 20;
pub const MATCH_WINDOW_MS: i64 = 600;
pub const LOW_CONFIDENCE_BELOW: f64 = 0.20;
/// About 160 words a minute.
pub const SPEECH_MS_PER_WORD: i64 = 380;
/// Parakeet word starts lead the speech onset. Measured on `fixtures/audio/call-2spk.wav`:
/// 160 to 280 ms over 12 utterances, mean 220 ms. Calibrate per engine.
pub const ONDEVICE_WORD_LEAD_MS: i64 = 200;
const REFINE_MS: i64 = 300;

pub fn normalize(w: &str) -> String {
    w.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// Imported words at the starts of equal slots across each cue. A cue's speech span is
/// capped at `SPEECH_MS_PER_WORD` per word, because timestamped-text cues run until the
/// next cue starts and so include the silence after the speech.
fn spread(cues: &[Cue]) -> Vec<(String, i64)> {
    let mut out = vec![];
    for c in cues {
        let toks: Vec<String> = c.text.split_whitespace().map(normalize).filter(|t| !t.is_empty()).collect();
        let n = toks.len() as i64;
        let span = (c.end_ms - c.start_ms).max(0).min(SPEECH_MS_PER_WORD * n);
        for (i, t) in toks.into_iter().enumerate() {
            out.push((t, c.start_ms + span * i as i64 / n));
        }
    }
    out
}

struct Index(HashMap<String, Vec<i64>>);

impl Index {
    fn new(words: &[&Word]) -> Self {
        let mut m: HashMap<String, Vec<i64>> = HashMap::new();
        for w in words {
            let k = normalize(&w.text);
            if !k.is_empty() {
                m.entry(k).or_default().push(w.start_ms as i64 + ONDEVICE_WORD_LEAD_MS);
            }
        }
        for v in m.values_mut() {
            v.sort_unstable();
        }
        Index(m)
    }

    /// Distance from `t` to the nearest on-device occurrence of `text`, if within the window.
    fn nearest(&self, text: &str, t: i64) -> Option<i64> {
        let v = self.0.get(text)?;
        let i = v.partition_point(|&x| x < t);
        let mut best: Option<i64> = None;
        for j in [i.wrapping_sub(1), i] {
            if let Some(&x) = v.get(j) {
                let d = (x - t).abs();
                if d <= MATCH_WINDOW_MS && best.is_none_or(|b| d < b) {
                    best = Some(d);
                }
            }
        }
        best
    }

    /// `(matched, total distance of matches)` at `offset`.
    fn score(&self, imported: &[(String, i64)], offset: i64) -> (u32, i64) {
        let mut n = 0;
        let mut dist = 0;
        for (text, t) in imported {
            if let Some(d) = self.nearest(text, t + offset) {
                n += 1;
                dist += d;
            }
        }
        (n, dist)
    }
}

/// Truncated L1 cost: matched words cost their distance, unmatched words the full window.
fn cost(s: (u32, i64), total: u32) -> i64 {
    s.1 + (total - s.0) as i64 * MATCH_WINDOW_MS
}

/// Aligns imported cues against on-device call words (system track, or every word when
/// there is no system track).
pub fn align(cues: &[Cue], words: &[Word]) -> Alignment {
    let has_system = words.iter().any(|w| w.track == TrackId::System);
    let target: Vec<&Word> = words.iter().filter(|w| !has_system || w.track == TrackId::System).collect();
    let imported = spread(cues);
    let total = imported.len() as u32;
    let index = Index::new(&target);

    let mut best: Option<(i64, i64, u32)> = None;
    let consider = |o: i64, best: &mut Option<(i64, i64, u32)>| {
        let s = index.score(&imported, o);
        let c = cost(s, total);
        if best.is_none_or(|b| c < b.1) {
            *best = Some((o, c, s.0));
        }
    };
    let mut o = -SEARCH_MS;
    while o <= SEARCH_MS {
        consider(o, &mut best);
        o += COARSE_STEP_MS;
    }
    let coarse = best.map_or(0, |b| b.0);
    let mut o = coarse - REFINE_MS;
    while o <= coarse + REFINE_MS {
        consider(o, &mut best);
        o += FINE_STEP_MS;
    }
    let (offset, _, matched) = best.unwrap_or((0, 0, 0));
    let low = total == 0 || (matched as f64) < LOW_CONFIDENCE_BELOW * total as f64;
    Alignment {
        offset_ms: if matched == 0 { 0 } else { offset },
        matched_words: matched,
        total_words: total,
        confidence: if low { Confidence::Low } else { Confidence::High },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::import::parse_transcript;

    #[derive(serde::Deserialize)]
    struct Raw {
        start_ms: u64,
        end_ms: u64,
        text: String,
    }

    fn call_words() -> Vec<Word> {
        let p = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/transcripts/call-2spk.ondevice.json");
        let raw: Vec<Raw> = serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap();
        raw.into_iter()
            .map(|r| Word { start_ms: r.start_ms, end_ms: r.end_ms, text: r.text, confidence: None, track: TrackId::System, speaker: "call".into() })
            .collect()
    }

    #[test]
    fn recovers_known_offset_for_every_format() {
        let words = call_words();
        for name in ["call-2spk.zoom.vtt", "call-2spk.teams.vtt", "call-2spk.srt", "call-2spk.txt"] {
            let p = format!("{}/../../fixtures/transcripts/{name}", env!("CARGO_MANIFEST_DIR"));
            let imp = parse_transcript(&std::fs::read(&p).unwrap(), name).unwrap();
            let t = std::time::Instant::now();
            let al = align(&imp.cues, &words);
            eprintln!("{name}: {al:?} in {:?}", t.elapsed());
            assert!((al.offset_ms - 1800).abs() <= 100, "{name}: {al:?}");
            assert_eq!(al.confidence, Confidence::High, "{name}");
            assert!(al.matched_words * 2 > al.total_words, "{name}: {al:?}");
        }
    }

    #[test]
    fn unrelated_text_is_low_confidence() {
        let cues = vec![Cue { start_ms: 0, end_ms: 4000, speaker: None, text: "zebra quantum walrus xylophone".into() }];
        let al = align(&cues, &call_words());
        assert_eq!(al.confidence, Confidence::Low);
    }
}
