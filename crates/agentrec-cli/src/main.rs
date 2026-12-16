use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::Context;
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
    /// Run processing again on a kept capture (`~/Recordings/agentrec/.work/<id>`).
    Process { work_dir: PathBuf },
    /// Start or stop recording in the running app (same as Ctrl+Alt+Shift+Space).
    Toggle,
    /// Toggle draw mode in the running app.
    Draw,
    /// Pause or resume the running recording.
    Pause,
    /// Mark this moment in the running recording.
    Mark,
    /// Show or hide the transcript overlay.
    Overlay,
    /// Show the control panel.
    Panel,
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
        Command::Process { work_dir } => cmd_process(&work_dir),
        Command::Toggle => cmd_control("toggle"),
        Command::Draw => cmd_control("draw"),
        Command::Pause => cmd_control("pause"),
        Command::Mark => cmd_control("mark"),
        Command::Overlay => cmd_control("overlay"),
        Command::Panel => cmd_control("panel"),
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
    let out = out.map(Path::to_path_buf).unwrap_or_else(agentrec_media::pipeline::library_dir);
    let dir = agentrec_media::importer::import_media(video, transcript, &out, title)?;
    println!("{}", dir.display());
    cmd_validate(&dir)
}

fn cmd_process(work_dir: &Path) -> anyhow::Result<ExitCode> {
    use agentrec_media::{pipeline, session::RecordingSession, transcribe::Engine};
    let session = RecordingSession::load(work_dir)?;
    let dir = pipeline::library_dir().join(bundle::bundle_dir_name(&session.local_stamp, &session.title));
    let mut last = String::new();
    let result = pipeline::process(&Engine::load, &session, &dir, |p| {
        let running = p.steps.iter().find(|s| s.status == pipeline::StepStatus::Running).map(|s| s.name.clone()).unwrap_or_default();
        if running != last {
            eprintln!("{:>3.0}%  {running}", p.progress * 100.0);
            last = running;
        }
    });
    match result {
        Ok(dir) => {
            println!("{}", dir.display());
            cmd_validate(&dir)
        }
        Err(f) => Err(f.error.context(format!("step failed: {}", f.step))),
    }
}

fn control_socket() -> PathBuf {
    let dir = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    dir.join("agentrec.sock")
}

fn cmd_control(action: &str) -> anyhow::Result<ExitCode> {
    use std::io::{BufRead, BufReader, Write};
    let path = control_socket();
    let mut s = std::os::unix::net::UnixStream::connect(&path)
        .map_err(|e| anyhow::anyhow!("agentrec is not running ({}: {e}). Start it with scripts/run-linux.sh", path.display()))?;
    writeln!(s, "{action}")?;
    let mut reply = String::new();
    BufReader::new(s).read_line(&mut reply)?;
    println!("{action}: {}", reply.trim());
    Ok(ExitCode::SUCCESS)
}
