//! Serves bundle media to the review player over http://127.0.0.1 with Range
//! support. WebKitGTK cannot play <video> through Tauri's custom asset scheme
//! on this Linux desktop, while GStreamer decodes the same files fine.
//! Only files inside the library folder are served, under a per-launch token.

use agentrec_media::pipeline::library_dir;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::OnceLock;

static BASE: OnceLock<String> = OnceLock::new();

pub fn base() -> String {
    BASE.get().cloned().unwrap_or_default()
}

pub fn serve() {
    let Ok(listener) = TcpListener::bind("127.0.0.1:0") else { return };
    let Ok(addr) = listener.local_addr() else { return };
    let token = format!("{:x}{:x}", agentrec_media::capture::wall_us(), std::process::id());
    let _ = BASE.set(format!("http://{addr}/{token}"));
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let token = token.clone();
            std::thread::spawn(move || {
                let _ = handle(stream, &token);
            });
        }
    });
}

fn percent_decode(s: &str) -> Vec<u8> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    out
}

fn content_type(p: &std::path::Path) -> &'static str {
    match p.extension().and_then(|e| e.to_str()) {
        Some("mp4") => "video/mp4",
        Some("vtt") => "text/vtt; charset=utf-8",
        Some("png") => "image/png",
        Some("wav") => "audio/wav",
        _ => "application/octet-stream",
    }
}

fn respond(stream: &mut TcpStream, status: &str) -> std::io::Result<()> {
    write!(stream, "HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
}

fn handle(mut stream: TcpStream, token: &str) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut request = String::new();
    reader.read_line(&mut request)?;
    let mut range: Option<(u64, Option<u64>)> = None;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 || line == "\r\n" {
            break;
        }
        let lower = line.to_ascii_lowercase();
        if let Some(v) = lower.strip_prefix("range: bytes=") {
            let (a, b) = v.trim().split_once('-').unwrap_or((v.trim(), ""));
            if let Ok(a) = a.parse() {
                range = Some((a, b.parse().ok()));
            }
        }
    }
    let mut parts = request.split_whitespace();
    let (method, target) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
    let Some(rel) = target.strip_prefix(&format!("/{token}")) else { return respond(&mut stream, "404 Not Found") };
    let path = PathBuf::from(String::from_utf8_lossy(&percent_decode(rel.split('?').next().unwrap_or(""))).into_owned());
    let (Ok(path), Ok(root)) = (path.canonicalize(), library_dir().canonicalize()) else { return respond(&mut stream, "404 Not Found") };
    if !path.starts_with(&root) || !path.is_file() {
        return respond(&mut stream, "403 Forbidden");
    }
    let mut file = std::fs::File::open(&path)?;
    let size = file.metadata()?.len();
    let (start, end) = match range {
        Some((a, b)) if a < size => (a, b.unwrap_or(size - 1).min(size - 1)),
        Some(_) => {
            return write!(stream, "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{size}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        }
        None => (0, size.saturating_sub(1)),
    };
    let len = if size == 0 { 0 } else { end - start + 1 };
    let status = if range.is_some() { "206 Partial Content" } else { "200 OK" };
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: {}\r\nContent-Length: {len}\r\nAccept-Ranges: bytes\r\nAccess-Control-Allow-Origin: *\r\n{}Connection: close\r\n\r\n",
        content_type(&path),
        if range.is_some() { format!("Content-Range: bytes {start}-{end}/{size}\r\n") } else { String::new() },
    )?;
    if method != "HEAD" {
        file.seek(SeekFrom::Start(start))?;
        std::io::copy(&mut file.take(len), &mut stream)?;
    }
    Ok(())
}
