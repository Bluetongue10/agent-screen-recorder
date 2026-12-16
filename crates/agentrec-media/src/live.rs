//! Live transcript for the overlay. A draft only: the final pass after stop
//! replaces it, and it is never written into the bundle.

use crate::capture::tail_raw;
use crate::ffmpeg::rms_db;
use crate::transcribe::Engine;
use serde::Serialize;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const WINDOW_MS: u64 = 6000;
const EVERY: Duration = Duration::from_millis(1500);

#[derive(Debug, Clone, Default)]
pub struct LiveSource {
    pub mic: Option<PathBuf>,
    pub system: Option<PathBuf>,
    /// Bundle ms at which the current segment's audio starts.
    pub seg_offset_ms: u64,
    pub paused: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct LiveLine {
    pub t_ms: u64,
    pub speaker: &'static str,
    pub text: String,
    pub draft: String,
}

#[derive(Debug, Clone)]
struct LiveWord {
    t: u64,
    end: u64,
    text: String,
    speaker: &'static str,
}

fn norm(w: &str) -> String {
    w.chars().filter(|c| c.is_alphanumeric()).flat_map(|c| c.to_lowercase()).collect()
}

pub struct LiveHandle {
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<Vec<u64>>>,
}

impl LiveHandle {
    /// Signals the pass to stop without waiting, so a caller holding a lock the
    /// update callback needs cannot deadlock. `done` gets the measured
    /// speech-to-commit latencies in ms once the thread exits.
    pub fn stop(mut self, done: impl FnOnce(Vec<u64>) + Send + 'static) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(t) = self.thread.take() {
            std::thread::spawn(move || done(t.join().unwrap_or_default()));
        }
    }
}

pub fn spawn(engine: Engine, src: Arc<Mutex<LiveSource>>, on_update: impl Fn(Vec<LiveLine>) + Send + 'static) -> LiveHandle {
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    let thread = std::thread::spawn(move || {
        let mut latencies = vec![];
        let Ok(mut session) = engine.session() else { return latencies };
        let mut committed: Vec<LiveWord> = vec![];
        let mut prev: Vec<LiveWord> = vec![];
        while !flag.load(Ordering::SeqCst) {
            let tick = Instant::now();
            let s = src.lock().unwrap().clone();
            if !s.paused {
                if let Some(mic_path) = &s.mic {
                    let mic = tail_raw(mic_path, WINDOW_MS);
                    let sys = s.system.as_ref().map(|p| tail_raw(p, WINDOW_MS)).unwrap_or_default();
                    let n = mic.len().max(sys.len());
                    let len = |p: &PathBuf| std::fs::metadata(p).map(|m| m.len() / 32).unwrap_or(0);
                    let audio_len_ms = len(mic_path).max(s.system.as_ref().map(len).unwrap_or(0));
                    let window_start = s.seg_offset_ms + audio_len_ms.saturating_sub(n as u64 / 16);
                    let at = |v: &[f32], i: usize| v.get(i + v.len() - n.min(v.len())).copied().unwrap_or(0.0);
                    let mix: Vec<f32> = (0..n).map(|i| (at(&mic, i) + at(&sys, i)).clamp(-1.0, 1.0)).collect();
                    let words = session.run(&mix, 0).unwrap_or_default();
                    let span = |v: &[f32], a: u64, b: u64| {
                        let off = n - v.len().min(n);
                        let (a, b) = ((a * 16) as usize, (b * 16) as usize);
                        let (a, b) = (a.saturating_sub(off).min(v.len()), b.saturating_sub(off).min(v.len()));
                        rms_db(&v[a..b])
                    };
                    let cur: Vec<LiveWord> = words
                        .iter()
                        .map(|w| LiveWord {
                            t: window_start + w.start_ms,
                            end: window_start + w.end_ms,
                            text: w.text.clone(),
                            speaker: if s.system.is_some() && span(&sys, w.start_ms, w.end_ms) > span(&mic, w.start_ms, w.end_ms) { "call" } else { "you" },
                        })
                        .collect();
                    let last_end = committed.last().map(|w| w.end).unwrap_or(0);
                    let now_ms = s.seg_offset_ms + audio_len_ms;
                    for w in &cur {
                        let agreed = prev.iter().any(|p| norm(&p.text) == norm(&w.text) && p.t.abs_diff(w.t) < 300);
                        if agreed && w.t >= last_end.saturating_sub(100) && !committed.iter().any(|c| c.t.abs_diff(w.t) < 100 && norm(&c.text) == norm(&w.text)) {
                            latencies.push(now_ms.saturating_sub(w.end) + tick.elapsed().as_millis() as u64);
                            committed.push(w.clone());
                        }
                    }
                    let last_end = committed.last().map(|w| w.end).unwrap_or(0);
                    let draft: Vec<&LiveWord> = cur.iter().filter(|w| w.t > last_end).collect();
                    prev = cur.clone();
                    on_update(lines(&committed, &draft));
                }
            }
            let spent = tick.elapsed();
            let wait = EVERY.saturating_sub(spent);
            let until = Instant::now() + wait;
            while Instant::now() < until && !flag.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(50));
            }
        }
        latencies
    });
    LiveHandle { stop, thread: Some(thread) }
}

fn lines(committed: &[LiveWord], draft: &[&LiveWord]) -> Vec<LiveLine> {
    let mut out: Vec<LiveLine> = vec![];
    let mut last: Option<&LiveWord> = None;
    for w in committed {
        let new = match last {
            None => true,
            Some(l) => l.speaker != w.speaker || w.t.saturating_sub(l.end) > 1500,
        };
        if new {
            out.push(LiveLine { t_ms: w.t, speaker: w.speaker, text: String::new(), draft: String::new() });
        }
        let line = out.last_mut().unwrap();
        if !line.text.is_empty() {
            line.text.push(' ');
        }
        line.text.push_str(&w.text);
        last = Some(w);
    }
    if let Some(first) = draft.first() {
        let text = draft.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ");
        match out.last_mut() {
            Some(l) if l.speaker == first.speaker && first.t.saturating_sub(last.map(|w| w.end).unwrap_or(0)) <= 1500 => l.draft = text,
            _ => out.push(LiveLine { t_ms: first.t, speaker: first.speaker, text: String::new(), draft: text }),
        }
    }
    let skip = out.len().saturating_sub(60);
    out.split_off(skip)
}
