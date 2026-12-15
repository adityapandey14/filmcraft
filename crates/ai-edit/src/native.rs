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
