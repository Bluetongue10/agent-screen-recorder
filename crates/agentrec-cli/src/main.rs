use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{bail, Context};
use clap::{Parser, Subcommand, ValueEnum};

use agentrec_core::{align, attach, bundle, import, schema, validate, Import};

#[derive(Parser)]
#[command(name = "agentrec", version, about = "Screen recordings that coding agents can read")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Check a bundle against the schema and its own references.
    Validate { bundle: PathBuf },
    /// Print the JSON Schema generated from the bundle types.
    Schema {
        #[arg(value_enum, default_value_t = SchemaKind::Manifest)]
        kind: SchemaKind,
    },
    /// Attach a meeting transcript (VTT, SRT, timestamped text, transcript.json) to a bundle.
    Attach { bundle: PathBuf, file: PathBuf },
    /// Make a bundle from an existing video and a transcript file.
    Import {
        video: PathBuf,
        #[arg(long)]
        transcript: PathBuf,
        #[arg(long)]
        title: Option<String>,
        #[arg(long)]
        out: Option<PathBuf>,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum SchemaKind {
    Manifest,
    Transcript,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let result = match cli.command {
        Command::Validate { bundle } => cmd_validate(&bundle),
        Command::Schema { kind } => cmd_schema(kind),
        Command::Attach { bundle, file } => cmd_attach(&bundle, &file),
        Command::Import { video, transcript, title, out } => cmd_import(&video, &transcript, title.as_deref(), out.as_deref()),
    };
    match result {
        Ok(code) => code,
        Err(e) => {
            eprintln!("error: {e:#}");
            ExitCode::FAILURE
        }
    }
}

fn cmd_validate(dir: &Path) -> anyhow::Result<ExitCode> {
    let report = validate::validate_bundle(dir);
    for w in &report.warnings {
        eprintln!("warning: {w}");
    }
    for e in &report.errors {
        eprintln!("error: {e}");
    }
    if !report.errors.is_empty() {
        eprintln!("invalid: {} ({} errors)", dir.display(), report.errors.len());
        return Ok(ExitCode::FAILURE);
    }
    let (m, t) = bundle::read_bundle(dir)?;
    println!("ok: {} ({} annotations, {} frames, {} words)", dir.display(), m.annotations.len(), m.frames.len(), t.words.len());
    Ok(ExitCode::SUCCESS)
}

fn cmd_schema(kind: SchemaKind) -> anyhow::Result<ExitCode> {
    let v = match kind {
        SchemaKind::Manifest => schema::manifest_schema(),
        SchemaKind::Transcript => schema::transcript_schema(),
    };
    print!("{}", schema::to_pretty(&v));
    Ok(ExitCode::SUCCESS)
}

fn cmd_attach(dir: &Path, file: &Path) -> anyhow::Result<ExitCode> {
    let (mut m, mut t) = bundle::read_bundle(dir)?;
    let bytes = std::fs::read(file).with_context(|| format!("reading {}", file.display()))?;
    let name = file.file_name().and_then(|n| n.to_str()).context("transcript file has no name")?.to_owned();
    let imp = import::parse_transcript(&bytes, &name)?;
    let al = align::align(&imp.cues, &t.words);

    let rel = format!("imports/{name}");
    std::fs::create_dir_all(dir.join("imports"))?;
    std::fs::write(dir.join(&rel), &bytes)?;

    attach::apply_import(&mut t, &imp, &al, &rel);
    m.transcript.granularity = t.granularity;
    m.imports.retain(|i| i.file != rel);
    m.imports.push(Import { file: rel.clone(), format: imp.format.clone(), offset_ms: al.offset_ms, matched_words: al.matched_words, confidence: al.confidence });
    m.captions = Some("captions.vtt".into());
    bundle::write_bundle_files(dir, &m, &t)?;

    let names: Vec<&str> = t.speakers.iter().filter(|s| s.source == agentrec_core::SpeakerSource::Import).map(|s| s.label.as_str()).collect();
    println!(
        "attached {rel} ({}): offset {:+} ms, {}/{} words matched, {} confidence; speakers: {}",
        imp.format,
        al.offset_ms,
        al.matched_words,
        al.total_words,
        if al.confidence == agentrec_core::Confidence::High { "high" } else { "low" },
        if names.is_empty() { "none named".to_owned() } else { names.join(", ") },
    );
    Ok(ExitCode::SUCCESS)
}

fn cmd_import(video: &Path, transcript: &Path, title: Option<&str>, out: Option<&Path>) -> anyhow::Result<ExitCode> {
    let _ = (video, transcript, title, out);
    bail!("`agentrec import` is not wired yet: it needs agentrec_media::importer::import_media")
}
