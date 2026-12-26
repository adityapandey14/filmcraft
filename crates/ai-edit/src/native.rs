//! Calling the providers from a desktop build (feature `native`): HTTPS with pure-Rust TLS and the
//! operating system's certificate verifier, and the Apple on-device helper process.
//!
//! The Apple helper (`filmcraft-apple-ai`, a small Swift program in `tools/apple-ai-helper`) is
//! found next to the running executable, then at `FILMCRAFT_APPLE_AI_HELPER`, then in
//! `~/.local/bin` and on `PATH`. It speaks JSON on stdin and stdout:
//!
//! - `filmcraft-apple-ai status` → `{"available":bool,"reason":str?}`
//! - `filmcraft-apple-ai generate` with `{"system":str,"prompt":str}` → `{"text":str}` or `{"error":str}`
//! - `filmcraft-apple-ai classify` with `{"images":[path]}` → `{"labels":[[str]]}`

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use serde_json::{Value, json};

use crate::providers::HttpRequest;
use crate::{AiError, Result};

/// Longest a provider may take to answer (local models on a laptop are slow).
const READ_TIMEOUT: Duration = Duration::from_secs(600);

fn agent() -> ureq::Agent {
    let provider = std::sync::Arc::new(rustls_rustcrypto::provider());
    ureq::Agent::config_builder()
        .tls_config(
            ureq::tls::TlsConfig::builder()
                .provider(ureq::tls::TlsProvider::Rustls)
                .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                .unversioned_rustls_crypto_provider(provider)
                .build(),
        )
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_recv_body(Some(READ_TIMEOUT))
        .timeout_recv_response(Some(READ_TIMEOUT))
        // a provider's 4xx carries its own explanation: read it instead of failing on the status
        .http_status_as_error(false)
        .build()
        .into()
}

/// Send a request; the status and the JSON body (a body that isn't JSON comes back as a string
/// under `error`).
pub fn send(req: &HttpRequest) -> Result<(u16, Value)> {
    let mut call = agent().post(&req.url);
    for (k, v) in &req.headers {
        call = call.header(k.as_str(), v.as_str());
    }
    let body = serde_json::to_string(&req.body).map_err(|e| AiError::Request(e.to_string()))?;
    let mut resp = call.send(body.as_bytes()).map_err(|e| AiError::Request(describe(&req.url, &e)))?;
    let status = resp.status().as_u16();
    let text = resp.body_mut().with_config().limit(32 * 1024 * 1024).read_to_string().map_err(|e| AiError::Request(format!("{}: {e}", host(&req.url))))?;
    let value = serde_json::from_str(&text).unwrap_or_else(|_| json!({"error": text.chars().take(400).collect::<String>()}));
    Ok((status, value))
}

fn host(url: &str) -> &str {
    url.split("://").nth(1).and_then(|r| r.split('/').next()).unwrap_or(url)
}

fn describe(url: &str, e: &ureq::Error) -> String {
    let h = host(url);
    match e {
        ureq::Error::Io(io) if io.kind() == std::io::ErrorKind::ConnectionRefused => {
            if h.starts_with("127.0.0.1") || h.starts_with("localhost") {
                format!("nothing answers at {h}: is the local model server (Ollama, LM Studio) running?")
            } else {
                format!("{h} refused the connection")
            }
        }
        ureq::Error::Timeout(_) => format!("{h} took too long to answer"),
        other => format!("{h}: {other}"),
    }
}

// --------------------------------------------------------------------------------------- Apple

/// Name of the helper executable.
pub const APPLE_HELPER: &str = "filmcraft-apple-ai";

/// Where the helper is, if installed.
pub fn apple_helper() -> Option<PathBuf> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    let mut places: Vec<PathBuf> = Vec::new();
    if let Some(dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)) {
        places.push(dir.join(APPLE_HELPER));
        // inside an app bundle, Contents/MacOS and Contents/Helpers
        places.push(dir.join("../Helpers").join(APPLE_HELPER));
    }
    if let Some(p) = std::env::var_os("FILMCRAFT_APPLE_AI_HELPER").filter(|v| !v.is_empty()) {
        places.insert(0, PathBuf::from(p));
    }
    if let Some(home) = std::env::var_os("HOME") {
        places.push(PathBuf::from(&home).join(".local/bin").join(APPLE_HELPER));
        places.push(PathBuf::from(home).join(".cargo/bin").join(APPLE_HELPER));
    }
    places.push(PathBuf::from("/usr/local/bin").join(APPLE_HELPER));
    places.push(PathBuf::from("/opt/homebrew/bin").join(APPLE_HELPER));
    if let Some(path) = std::env::var_os("PATH") {
        places.extend(std::env::split_paths(&path).map(|d| d.join(APPLE_HELPER)));
    }
    places.into_iter().find(|p| p.is_file())
}

fn run_helper(args: &[&str], input: &Value, timeout: Duration) -> Result<Value> {
    let helper = apple_helper().ok_or_else(|| {
        AiError::NotConfigured(if cfg!(target_os = "macos") {
            format!("Apple Intelligence: the {APPLE_HELPER} helper is not installed (see tools/apple-ai-helper/README.md)")
        } else {
            "Apple Intelligence runs only on a Mac".into()
        })
    })?;
    let mut child = Command::new(&helper)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| AiError::NotConfigured(format!("can't start {}: {e}", helper.display())))?;
    if let Some(mut stdin) = child.stdin.take() {
        let bytes = serde_json::to_vec(input).map_err(|e| AiError::Request(e.to_string()))?;
        stdin.write_all(&bytes).map_err(|e| AiError::Request(format!("{APPLE_HELPER}: {e}")))?;
    }
    // wait with a deadline, reading the output on a thread so a full pipe can't block the helper
    let mut stdout = child.stdout.take();
    let reader = std::thread::spawn(move || {
        let mut s = String::new();
        if let Some(out) = stdout.as_mut() {
            let _ = out.read_to_string(&mut s);
        }
        s
    });
    let start = std::time::Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) if start.elapsed() > timeout => {
                let _ = child.kill();
                return Err(AiError::Request(format!("{APPLE_HELPER} took longer than {} s", timeout.as_secs())));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(e) => return Err(AiError::Request(format!("{APPLE_HELPER}: {e}"))),
        }
    };
    let out = reader.join().unwrap_or_default();
    let mut err = String::new();
    if let Some(mut e) = child.stderr.take() {
        let _ = e.read_to_string(&mut err);
    }
    let v: Value = serde_json::from_str(out.trim()).map_err(|_| {
        AiError::BadAnswer(format!(
            "{APPLE_HELPER} ({status}) gave no JSON: {}",
            if err.trim().is_empty() { out.trim() } else { err.trim() }.chars().take(300).collect::<String>()
        ))
    })?;
    if let Some(e) = v.get("error").and_then(Value::as_str) {
        return Err(AiError::Request(format!("Apple Intelligence: {e}")));
    }
    Ok(v)
}

/// Whether Apple's on-device model can be used now, and if not, why.
pub fn apple_status() -> std::result::Result<(), String> {
    let v = run_helper(&["status"], &json!({}), Duration::from_secs(20)).map_err(|e| e.to_string())?;
    if v.get("available").and_then(Value::as_bool) == Some(true) {
        Ok(())
    } else {
        Err(v.get("reason").and_then(Value::as_str).unwrap_or("Apple Intelligence is not available on this Mac").to_string())
    }
}

/// Ask Apple's on-device model.
pub fn apple_generate(system: &str, prompt: &str) -> Result<String> {
    let v = run_helper(&["generate"], &json!({"system": system, "prompt": prompt}), Duration::from_secs(300))?;
    v.get("text").and_then(Value::as_str).map(str::to_string).ok_or_else(|| AiError::BadAnswer("the on-device model gave no text".into()))
}

/// Labels for still images from Apple Vision (most likely first), one list per image.
pub fn apple_classify(images: &[PathBuf]) -> Result<Vec<Vec<String>>> {
    let paths: Vec<String> = images.iter().map(|p| p.to_string_lossy().into_owned()).collect();
    let v = run_helper(&["classify"], &json!({"images": paths}), Duration::from_secs(120))?;
    let labels = v
        .get("labels")
        .and_then(Value::as_array)
        .map(|a| a.iter().map(|l| l.as_array().map(|l| l.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default()).collect())
        .unwrap_or_default();
    Ok(labels)
}

// ------------------------------------------------------------------------------- Video links

/// Largest video a link may bring in.
const MAX_VIDEO_BYTES: u64 = 2 * 1024 * 1024 * 1024;
/// Name of the free downloader FilmCraft uses for pages that hold a video, when it is installed.
pub const PAGE_DOWNLOADER: &str = "yt-dlp";
/// File endings of videos a link can point straight at.
const VIDEO_EXT: &[&str] = &["mp4", "mov", "m4v", "webm", "mkv", "avi"];

/// Where the page downloader is, if installed: `FILMCRAFT_YT_DLP`, then `~/.local/bin`, Homebrew and `PATH`.
pub fn page_downloader() -> Option<PathBuf> {
    let exe = if cfg!(windows) { format!("{PAGE_DOWNLOADER}.exe") } else { PAGE_DOWNLOADER.to_string() };
    let mut places: Vec<PathBuf> = Vec::new();
    if let Some(p) = std::env::var_os("FILMCRAFT_YT_DLP").filter(|v| !v.is_empty()) {
        places.push(PathBuf::from(p));
    }
    if let Some(home) = std::env::var_os("HOME") {
        places.push(PathBuf::from(home).join(".local/bin").join(&exe));
    }
    places.push(PathBuf::from("/opt/homebrew/bin").join(&exe));
    places.push(PathBuf::from("/usr/local/bin").join(&exe));
    if let Some(path) = std::env::var_os("PATH") {
        places.extend(std::env::split_paths(&path).map(|d| d.join(&exe)));
    }
    places.into_iter().find(|p| p.is_file())
}

/// Bring the video a link points at into `dir` and return its path. A link straight to a video
/// file is downloaded as it is; a page that holds a video (a post on a video site) goes through
/// the page downloader when it is installed. Nothing is signed in to: a video that only shows to
/// a signed-in viewer can't be fetched, and the error says to save it and choose the file.
pub fn fetch_video(url: &str, dir: &Path) -> std::result::Result<PathBuf, String> {
    let url = url.trim();
    let lower = url.to_ascii_lowercase();
    if !(lower.starts_with("https://") || lower.starts_with("http://")) {
        return Err("the link has to start with https:// or http://".into());
    }
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let path_part = lower.split(['?', '#']).next().unwrap_or_default();
    let ext = path_part.rsplit('/').next().and_then(|f| f.rsplit_once('.')).map(|(_, e)| e.to_string()).unwrap_or_default();
    let mut resp = agent().get(url).call().map_err(|e| describe(url, &e))?;
    let status = resp.status().as_u16();
    let kind = resp.headers().get("content-type").and_then(|v| v.to_str().ok()).unwrap_or_default().to_ascii_lowercase();
    let is_video = kind.starts_with("video/") || (VIDEO_EXT.contains(&ext.as_str()) && (kind.is_empty() || kind.starts_with("application/octet-stream")));
    if (200..300).contains(&status) && is_video {
        let ext = if VIDEO_EXT.contains(&ext.as_str()) {
            ext
        } else {
            kind.trim_start_matches("video/").split(';').next().map(|e| if e == "quicktime" { "mov" } else { e }).unwrap_or("mp4").to_string()
        };
        let path = unique_path(dir, &link_name(url), &ext);
        let mut reader = resp.body_mut().with_config().limit(MAX_VIDEO_BYTES).reader();
        let mut file = std::fs::File::create(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        if let Err(e) = std::io::copy(&mut reader, &mut file) {
            let _ = std::fs::remove_file(&path);
            return Err(format!("{}: the download stopped: {e}", host(url)));
        }
        return Ok(path);
    }
    drop(resp);
    // a page: the downloader knows how to find the video in it
    let Some(tool) = page_downloader() else {
        return Err(format!(
            "{} is a page, not a video file. To take videos from pages like this one FilmCraft uses the free {PAGE_DOWNLOADER} tool, which isn't installed. Install it, or save the video and choose the file",
            host(url)
        ));
    };
    let stem = unique_path(dir, &link_name(url), "x").with_extension("");
    let template = format!("{}.%(ext)s", stem.to_string_lossy());
    // a single file with picture and sound together, so no merging tool is needed; analysis needs no more than 1080p
    let out = Command::new(&tool)
        .args([
            "--no-playlist",
            "--no-warnings",
            "--no-progress",
            "--restrict-filenames",
            "--max-filesize",
            "2G",
            "-f",
            "b[ext=mp4][height<=1080]/b[height<=1080]/b",
        ])
        .args(["-o", &template, "--print", "after_move:filepath", "--"])
        .arg(url)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("can't start {}: {e}", tool.display()))?;
    let printed = String::from_utf8_lossy(&out.stdout);
    let saved = printed.lines().map(str::trim).filter(|l| !l.is_empty()).map(PathBuf::from).rfind(|p| p.is_file());
    match saved {
        Some(p) if out.status.success() => Ok(p),
        _ => {
            let err = String::from_utf8_lossy(&out.stderr);
            let low = err.to_ascii_lowercase();
            let why = if low.contains("login") || low.contains("sign in") || low.contains("cookies") || low.contains("private") {
                format!("{} shows this video only to signed-in viewers, so FilmCraft can't fetch it", host(url))
            } else if low.contains("unsupported url") {
                format!("FilmCraft can't find a video on {}", host(url))
            } else {
                // yt-dlp's last line, without its "ERROR: [site] id:" prefix
                let line = err.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("it gave no reason").trim();
                let line = line.trim_start_matches("ERROR:").trim();
                let line = if line.starts_with('[') { line.split_once(": ").map_or(line, |x| x.1) } else { line };
                let line: String = line.chars().take(200).collect();
                format!("{} could not be fetched ({})", host(url), line.trim_end_matches(['.', ' ']))
            };
            Err(format!("{why}. Save the video from the site or app and choose the file instead"))
        }
    }
}

/// A file name for a link's video: the site and the last part of the address
/// (`instagram Dgc1Ok-IdEH`), so the reference is recognisable in the project.
fn link_name(url: &str) -> String {
    let rest = url.split("://").nth(1).unwrap_or(url);
    let rest = rest.split(['?', '#']).next().unwrap_or_default();
    let mut parts = rest.split('/').filter(|p| !p.is_empty());
    let site = parts.next().unwrap_or_default().trim_start_matches("www.").trim_start_matches("m.");
    let site = site.split('.').next().unwrap_or_default();
    let last = parts.next_back().unwrap_or_default();
    let last = last.rsplit_once('.').map_or(last, |(a, _)| a);
    let clean = |x: &str| x.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').take(40).collect::<String>();
    let name = [clean(site), clean(last)].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" ");
    if name.is_empty() { "reference".into() } else { name }
}

fn unique_path(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    let mut p = dir.join(format!("{stem}.{ext}"));
    let mut k = 2;
    while p.exists() || p.with_extension("mp4").exists() {
        p = dir.join(format!("{stem} ({k}).{ext}"));
        k += 1;
    }
    p
}
