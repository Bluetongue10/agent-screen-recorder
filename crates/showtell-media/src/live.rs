//! Live transcript for the overlay. A draft only: the final pass after stop
//! replaces it, and it is never written into the bundle.

use crate::capture::audio_window;
use crate::ffmpeg::rms_db;
use crate::transcribe::{Engine, RawWord};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const WINDOW_MS: u64 = 3600;
const EVERY: Duration = Duration::from_millis(750);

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

fn norm(w: &str) -> String {
    w.chars().filter(|c| c.is_alphanumeric()).flat_map(|c| c.to_lowercase()).collect()
}

pub struct LiveHandle {
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<Vec<u64>>>,
}

impl Drop for LiveHandle {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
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
        let mut mic = Track::default();
        let mut system = Track::default();
        while !flag.load(Ordering::SeqCst) {
            let tick = Instant::now();
            let s = src.lock().unwrap().clone();
            if !s.paused {
                for (is_mic, path) in [(true, s.mic.as_ref()), (false, s.system.as_ref())] {
                    let track = if is_mic { &mut mic } else { &mut system };
                    let Some(path) = path else { continue };
                    if track.path.as_ref() != Some(path) {
                        track.path = Some(path.clone());
                        track.previous.clear();
                        track.audio_ms = 0;
                    }
                    let Some((audio_ms, samples)) = audio_window(path, WINDOW_MS) else { continue };
                    if audio_ms <= track.audio_ms { continue; }
                    let started = Instant::now();
                    let end = s.seg_offset_ms + audio_ms;
                    let start = end.saturating_sub(samples.len() as u64 / 16);
                    let words = if rms_db(&samples) < -60.0 {
                        Vec::new()
                    } else {
                        match session.run(&samples, start) {
                            Ok(words) => words,
                            Err(e) => {
                                eprintln!("live transcription: {e:#}");
                                continue;
                            }
                        }
                    };
                    if flag.load(Ordering::SeqCst) { return latencies; }
                    let current = src.lock().unwrap();
                    if current.paused || current.mic != s.mic { break; }
                    drop(current);
                    track.audio_ms = audio_ms;
                    let now = end + started.elapsed().as_millis() as u64;
                    latencies.extend(track.update(words, now));
                    let mut lines = mic.lines("you");
                    lines.extend(system.lines("call"));
                    lines.sort_by_key(|l| l.t_ms);
                    on_update(lines.split_off(lines.len().saturating_sub(60)));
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

#[derive(Default)]
struct Track {
    path: Option<PathBuf>,
    audio_ms: u64,
    previous: Vec<RawWord>,
    committed: Vec<RawWord>,
}

impl Track {
    fn update(&mut self, words: Vec<RawWord>, now: u64) -> Vec<u64> {
        let mut delays = Vec::new();
        for word in &words {
            if let Some(last) = self.committed.last() {
                if word.start_ms <= last.start_ms || word.start_ms + 100 < last.end_ms {
                    continue;
                }
                if word.start_ms - last.start_ms < 300 && norm(&last.text) == norm(&word.text) {
                    continue;
                }
            }
            if self.previous.iter().any(|p| p.start_ms.abs_diff(word.start_ms) < 300 && norm(&p.text) == norm(&word.text)) {
                delays.push(now.saturating_sub(word.end_ms));
                self.committed.push(word.clone());
            }
        }
        self.previous = words;
        delays
    }

    fn lines(&self, speaker: &'static str) -> Vec<LiveLine> {
        let mut out: Vec<LiveLine> = Vec::new();
        let last = self.committed.last();
        let draft = self.previous.iter().filter(|w| last.is_none_or(|c| w.start_ms > c.start_ms && w.start_ms >= c.end_ms));
        let mut end = 0;
        for (word, pending) in self.committed.iter().map(|w| (w, false)).chain(draft.map(|w| (w, true))) {
            if out.last().is_none_or(|line| word.start_ms > end + 1200 || word.start_ms > line.t_ms + 5000 || line.text.ends_with(['.', '?', '!'])) {
                out.push(LiveLine { t_ms: word.start_ms, speaker, text: String::new(), draft: String::new() });
            }
            let line = out.last_mut().unwrap();
            let text = if pending { &mut line.draft } else { &mut line.text };
            if !text.is_empty() { text.push(' '); }
            text.push_str(&word.text);
            end = word.end_ms;
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(text: &str) -> RawWord {
        RawWord { start_ms: 50, end_ms: 250, text: text.into(), confidence: None }
    }

    #[test]
    fn simultaneous_tracks_agree_independently() {
        let mut mic = Track::default();
        let mut system = Track::default();
        assert!(mic.update(vec![word("hello")], 400).is_empty());
        assert!(system.update(vec![word("checkout")], 400).is_empty());
        assert_eq!(mic.lines("you")[0].draft, "hello");
        assert_eq!(system.update(vec![word("checkout")], 1000), [750]);
        assert_eq!(mic.update(vec![word("Hello.")], 1200), [950]);
        assert!(mic.update(vec![word("Hello.")], 1600).is_empty());
        assert_eq!(mic.lines("you")[0].text, "Hello.");
        assert_eq!(system.lines("call")[0].text, "checkout");
    }
}
