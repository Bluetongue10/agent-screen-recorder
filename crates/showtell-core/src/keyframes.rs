use crate::model::{Annotation, Frame, FrameReason, Ms, Word};

pub const GROUP_MS: Ms = 3000;
pub const EDGE_MS: Ms = 500;
pub const WORDS_AROUND_MS: Ms = 4000;
pub const MAX_FRAMES: usize = 20;

/// Inclusive index range of words overlapping `t ± WORDS_AROUND_MS`.
pub fn words_around(words: &[Word], t: Ms) -> Option<[u32; 2]> {
    let (lo, hi) = (t.saturating_sub(WORDS_AROUND_MS), t + WORDS_AROUND_MS);
    let mut idx = words.iter().enumerate().filter(|(_, w)| w.start_ms <= hi && w.end_ms >= lo).map(|(i, _)| i as u32);
    let first = idx.next()?;
    let last = idx.last().unwrap_or(first);
    Some([first, last])
}

pub fn select_frames(anns: &[Annotation], words: &[Word], duration_ms: Ms, max: usize) -> Vec<Frame> {
    let mut sorted: Vec<&Annotation> = anns.iter().collect();
    sorted.sort_by_key(|a| a.t());
    let mut groups: Vec<Vec<&Annotation>> = vec![];
    for a in sorted {
        match groups.last_mut() {
            Some(g) if a.t() - g[g.len() - 1].t() <= GROUP_MS
                && g.iter().all(|prior| prior.stroke().is_some_and(|s| s.t_cleared.is_none_or(|t| t > a.t()))) => g.push(a),
            _ => groups.push(vec![a]),
        }
    }
    let mut picked: Vec<(Ms, FrameReason, Vec<String>)> = groups
        .into_iter()
        .map(|g| {
            let t = g[g.len() - 1].t().min(duration_ms);
            let reason = if matches!(g.last(), Some(Annotation::Mark { .. })) { FrameReason::Mark } else { FrameReason::Annotation };
            (t, reason, g.iter().map(|a| a.id().to_owned()).collect())
        })
        .collect();
    picked.truncate(max);
    let start = EDGE_MS.min(duration_ms);
    let end = duration_ms.saturating_sub(EDGE_MS);
    for (t, reason) in [(start, FrameReason::Start), (end, FrameReason::End)] {
        if picked.len() < max && !picked.iter().any(|p| p.0 == t) {
            picked.push((t, reason, vec![]));
        }
    }
    picked.sort_by_key(|p| p.0);
    picked
        .into_iter()
        .enumerate()
        .map(|(i, (t, reason, annotations))| Frame {
            id: format!("f{:02}", i + 1),
            t,
            reason,
            annotations,
            file: format!("frames/f{:02}.png", i + 1),
            clean_file: None,
            words: words_around(words, t),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Stroke;

    fn bx(id: &str, t_end: Ms) -> Annotation {
        Annotation::Box { stroke: Stroke { id: id.into(), t_start: t_end - 300, t_end, t_cleared: None, color: None, bbox: [0, 0, 10, 10] } }
    }

    #[test]
    fn a_mark_never_moves_a_frame_past_clear_or_an_earlier_mark() {
        let mut drawing = bx("a1", 800);
        if let Annotation::Box { stroke } = &mut drawing { stroke.t_cleared = Some(1000); }
        let mark = |id: &str, t| Annotation::Mark { id: id.into(), t, label: None, at: None };
        let frames = select_frames(&[drawing, mark("m1", 1200), mark("m2", 1300)], &[], 3000, 20);
        assert_eq!(frames.iter().filter(|f| !f.annotations.is_empty()).map(|f| f.t).collect::<Vec<_>>(), [800, 1200, 1300]);
    }

    #[test]
    fn groups_caps_and_numbers() {
        let anns = vec![bx("a2", 6000), bx("a1", 5000), Annotation::Mark { id: "m1".into(), t: 20000, label: None, at: None }];
        let f = select_frames(&anns, &[], 30000, 20);
        let got: Vec<(&str, Ms, FrameReason, Vec<String>)> = f.iter().map(|f| (f.id.as_str(), f.t, f.reason, f.annotations.clone())).collect();
        assert_eq!(
            got,
            vec![
                ("f01", 500, FrameReason::Start, vec![]),
                ("f02", 6000, FrameReason::Annotation, vec!["a1".to_string(), "a2".to_string()]),
                ("f03", 20000, FrameReason::Mark, vec!["m1".to_string()]),
                ("f04", 29500, FrameReason::End, vec![]),
            ]
        );
        assert_eq!(f[1].file, "frames/f02.png");
        let capped = select_frames(&anns, &[], 30000, 2);
        assert_eq!(capped.iter().map(|f| f.reason).collect::<Vec<_>>(), [FrameReason::Annotation, FrameReason::Mark]);
    }
}
