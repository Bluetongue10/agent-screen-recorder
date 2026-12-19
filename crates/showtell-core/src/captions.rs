use std::fmt::Write;

use crate::model::{Ms, Transcript};

pub const LINE_CHARS: usize = 42;
pub const CUE_LINES: usize = 2;

pub fn vtt_time(ms: Ms) -> String {
    format!("{:02}:{:02}:{:02}.{:03}", ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000)
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

struct Tok {
    text: String,
    start: Ms,
    end: Ms,
}

/// Greedy wrap of tokens into lines of at most `LINE_CHARS`; returns token index ranges per line.
fn wrap(toks: &[Tok]) -> Vec<(usize, usize)> {
    let mut lines = vec![];
    let (mut first, mut len) = (0, 0);
    for (i, t) in toks.iter().enumerate() {
        let w = t.text.chars().count();
        if i > first && len + 1 + w > LINE_CHARS {
            lines.push((first, i));
            first = i;
            len = w;
        } else {
            len += if i > first { 1 + w } else { w };
        }
    }
    if first < toks.len() {
        lines.push((first, toks.len()));
    }
    lines
}

pub fn render_vtt(t: &Transcript) -> String {
    let mut out = String::from("WEBVTT\n");
    for seg in &t.segments {
        let toks: Vec<Tok> = match seg.words {
            Some([a, b]) if (b as usize) < t.words.len() && a <= b => t.words[a as usize..=b as usize]
                .iter()
                .map(|w| Tok { text: w.text.clone(), start: w.start_ms, end: w.end_ms })
                .collect(),
            _ => {
                let parts: Vec<&str> = seg.text.split_whitespace().collect();
                let n = parts.len().max(1) as u64;
                let span = seg.end_ms.saturating_sub(seg.start_ms);
                parts
                    .iter()
                    .enumerate()
                    .map(|(i, p)| Tok {
                        text: (*p).to_owned(),
                        start: seg.start_ms + span * i as u64 / n,
                        end: seg.start_ms + span * (i as u64 + 1) / n,
                    })
                    .collect()
            }
        };
        if toks.is_empty() {
            continue;
        }
        let label = esc(t.speaker_label(&seg.speaker));
        let lines = wrap(&toks);
        for chunk in lines.chunks(CUE_LINES) {
            let (a, b) = (chunk[0].0, chunk[chunk.len() - 1].1);
            let start = if a == 0 { seg.start_ms.min(toks[0].start) } else { toks[a].start };
            let end = if b == toks.len() { seg.end_ms.max(toks[b - 1].end) } else { toks[b].start };
            let _ = write!(out, "\n{} --> {}\n<v {label}>", vtt_time(start), vtt_time(end.max(start + 1)));
            let text: Vec<String> = chunk
                .iter()
                .map(|&(x, y)| esc(&toks[x..y].iter().map(|t| t.text.as_str()).collect::<Vec<_>>().join(" ")))
                .collect();
            let _ = writeln!(out, "{}", text.join("\n"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Granularity, Segment, Speaker, SpeakerSource, TrackId};

    #[test]
    fn long_segment_splits_into_two_line_cues() {
        let mut t = Transcript::empty("en");
        t.granularity = Granularity::Cue;
        t.speakers.push(Speaker { id: "priya".into(), label: "Priya".into(), source: SpeakerSource::Import });
        let text = "The payment step. When the card form loads, the pay button stays grey and nothing happens at all, even after a reload of the page.";
        t.segments.push(Segment { start_ms: 1000, end_ms: 9000, track: TrackId::Import, speaker: "priya".into(), text: text.into(), words: None });
        let vtt = render_vtt(&t);
        assert!(vtt.starts_with("WEBVTT\n"));
        let cues: Vec<&str> = vtt.split("\n\n").skip(1).collect();
        assert_eq!(cues.len(), 2, "{vtt}");
        for c in &cues {
            let lines: Vec<&str> = c.trim_end().lines().skip(1).collect();
            assert!(lines.len() <= 2);
            assert!(lines[0].starts_with("<v Priya>"));
            assert!(lines[0].trim_start_matches("<v Priya>").chars().count() <= 42);
            assert!(lines.iter().skip(1).all(|l| l.chars().count() <= 42));
        }
        assert!(cues[0].starts_with("00:00:01.000 --> "));
        assert!(cues[1].contains("--> 00:00:09.000"));
    }
}
