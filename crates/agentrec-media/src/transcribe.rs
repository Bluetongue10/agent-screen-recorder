use anyhow::{Context, Result};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use transcribe_cpp::{Model, ModelOptions, RunOptions};

pub const ENGINE: &str = "transcribe.cpp 0.6.0";
pub const MODEL_ID: &str = "parakeet-tdt-0.6b-v3";
const MODEL_FILE: &str = "parakeet-tdt-0.6b-v3-Q8_0.gguf";
const MODEL_URL: &str = "https://huggingface.co/handy-computer/parakeet-tdt-0.6b-v3-gguf/resolve/main/parakeet-tdt-0.6b-v3-Q8_0.gguf";

#[derive(Debug, Clone)]
pub struct RawWord {
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
    pub confidence: Option<f32>,
}

pub fn model_path() -> PathBuf {
    if let Some(p) = std::env::var_os("AGENTREC_MODEL") {
        return PathBuf::from(p);
    }
    crate::data_dir().join("models").join(MODEL_FILE)
}

/// Download the model on first run. Nothing else ever goes over the network.
pub fn ensure_model() -> Result<PathBuf> {
    let p = model_path();
    if p.exists() {
        return Ok(p);
    }
    std::fs::create_dir_all(p.parent().unwrap())?;
    let part = p.with_extension("part");
    let st = std::process::Command::new("curl")
        .args(["-fsSL", "-o", &part.to_string_lossy(), MODEL_URL])
        .status()
        .context("curl")?;
    anyhow::ensure!(st.success(), "model download failed: {MODEL_URL}");
    std::fs::rename(&part, &p)?;
    Ok(p)
}

#[derive(Clone)]
pub struct Engine {
    model: Arc<Model>,
}

impl Engine {
    pub fn load() -> Result<Self> {
        let p = ensure_model()?;
        // Metal can be missing on virtual Macs; the CPU always works.
        let model = Model::load(&p)
            .or_else(|_| Model::load_with(&p, &ModelOptions { backend: transcribe_cpp::Backend::Cpu, ..Default::default() }))
            .with_context(|| format!("load {}", p.display()))?;
        Ok(Engine { model: Arc::new(model) })
    }

    pub fn session(&self) -> Result<Session> {
        Ok(Session { inner: self.model.session()?, ts: self.model.capabilities()?.max_timestamp_kind })
    }
}

pub struct Session {
    inner: transcribe_cpp::Session,
    ts: transcribe_cpp::TimestampKind,
}

const CHUNK_MS: u64 = 60_000;

impl Session {
    /// Word-timed transcription of 16 kHz mono audio. Long audio is cut into
    /// chunks at the quietest 100 ms near each 60 s boundary.
    pub fn transcribe(&mut self, pcm: &[f32], mut progress: impl FnMut(f32)) -> Result<Vec<RawWord>> {
        let mut out = vec![];
        let mut start = 0usize;
        while start < pcm.len() {
            let end = chunk_end(pcm, start);
            out.extend(self.run(&pcm[start..end], start as u64 / 16)?);
            progress(end as f32 / pcm.len() as f32);
            start = end;
        }
        let total_ms = pcm.len() as u64 / 16;
        for w in &mut out {
            w.end_ms = w.end_ms.min(total_ms);
            w.start_ms = w.start_ms.min(w.end_ms);
        }
        Ok(out)
    }

    pub fn run(&mut self, pcm: &[f32], offset_ms: u64) -> Result<Vec<RawWord>> {
        if pcm.len() < 16_000 / 4 {
            return Ok(vec![]);
        }
        let res = self.inner.run(pcm, &RunOptions { timestamps: self.ts, ..Default::default() })?;
        Ok(res
            .words
            .iter()
            .map(|w| {
                let toks = res.tokens.iter().skip(w.first_token.max(0) as usize).take(w.n_tokens.max(0) as usize);
                let ps: Vec<f32> = toks.map(|t| t.p).collect();
                RawWord {
                    start_ms: offset_ms + w.t0_ms.max(0) as u64,
                    end_ms: offset_ms + w.t1_ms.max(0) as u64,
                    text: w.text.trim().to_string(),
                    confidence: (!ps.is_empty()).then(|| ps.iter().sum::<f32>() / ps.len() as f32),
                }
            })
            .filter(|w| !w.text.is_empty())
            .collect())
    }
}

fn chunk_end(pcm: &[f32], start: usize) -> usize {
    let chunk = (CHUNK_MS * 16) as usize;
    if pcm.len() - start <= chunk + chunk / 4 {
        return pcm.len();
    }
    let win = 1600;
    let lo = start + chunk - 10 * 16_000;
    let hi = start + chunk;
    (lo..hi)
        .step_by(win)
        .min_by(|&a, &b| {
            let e = |i: usize| pcm[i..(i + win).min(pcm.len())].iter().map(|s| s * s).sum::<f32>();
            e(a).total_cmp(&e(b))
        })
        .map(|i| i + win / 2)
        .unwrap_or(hi)
}

pub fn transcribe_file(engine: &Engine, wav: &Path, progress: impl FnMut(f32)) -> Result<Vec<RawWord>> {
    let pcm = crate::ffmpeg::read_wav16k(wav)?;
    engine.session()?.transcribe(&pcm, progress)
}
