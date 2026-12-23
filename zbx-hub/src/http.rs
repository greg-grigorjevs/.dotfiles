use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use serde_json::Value;

fn write_curl_headers(child: &mut std::process::Child, headers: &[(&str, &str)], label: &str) -> Result<(), String> {
    if let Some(mut stdin) = child.stdin.take() {
        let mut config_buf = String::new();
        for (name, val) in headers {
            let clean_name = name.replace(['\r', '\n'], "");
            let clean_val = val.replace(['\r', '\n'], "");
            let combined = format!("{clean_name}: {clean_val}");
            let escaped = combined.replace('\\', "\\\\").replace('"', "\\\"");
            config_buf.push_str(&format!("header = \"{escaped}\"\n"));
        }
        stdin
            .write_all(config_buf.as_bytes())
            .map_err(|e| format!("{label} curl stdin write failed: {e}"))?;
    }
    Ok(())
}

/// Execute an HTTP GET via `/usr/bin/curl`, passing headers on stdin via `-K -`
/// so secrets never appear in process argv.
pub fn get_json(
    url: &str,
    headers: &[(&str, &str)],
    timeout_secs: u64,
    insecure_tls: bool,
    label: &str,
) -> Result<Value, String> {
    let mut cmd = Command::new("/usr/bin/curl");
    cmd.arg("-sS")
        .arg("--max-time")
        .arg(timeout_secs.to_string())
        .arg("-w")
        .arg("\n%{http_code}")
        .arg("-K")
        .arg("-");
    if insecure_tls {
        cmd.arg("-k");
    }
    cmd.arg("--").arg(url);
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("{label} curl spawn failed: {e}"))?;

    write_curl_headers(&mut child, headers, label)?;

    let output = child
        .wait_with_output()
        .map_err(|e| format!("{label} curl wait failed: {e}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if stderr.is_empty() {
            format!("{label} curl failed ({})", output.status)
        } else {
            format!("{label}: {stderr}")
        });
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let (body, status_str) = match stdout.rsplit_once('\n') {
        Some((b, s)) => (b, s.trim()),
        None => ("", stdout.trim()),
    };

    let status: u16 = status_str
        .parse()
        .map_err(|_| format!("{label} returned invalid HTTP status '{status_str}'"))?;

    if !(200..300).contains(&status) {
        return Err(format!("{label} HTTP {status}"));
    }

    serde_json::from_str(body).map_err(|e| format!("{label} returned invalid JSON: {e}"))
}

/// Download a binary resource to `dest_path` atomically via `/usr/bin/curl`,
/// passing headers on stdin via `-K -` so secrets never appear in process argv.
pub fn download_file(
    url: &str,
    headers: &[(&str, &str)],
    dest_path: &Path,
    timeout_secs: u64,
    insecure_tls: bool,
    label: &str,
) -> Result<(), String> {
    if let Some(parent) = dest_path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("{label} failed to create dir {}: {e}", parent.display()))?;
    }

    let tmp_name = format!(
        "{}.tmp.{}",
        dest_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("attachment"),
        std::process::id()
    );
    let tmp_path = dest_path.with_file_name(tmp_name);

    let mut cmd = Command::new("/usr/bin/curl");
    cmd.arg("-sSL")
        .arg("--max-time")
        .arg(timeout_secs.to_string())
        .arg("-o")
        .arg(&tmp_path)
        .arg("-w")
        .arg("%{http_code}")
        .arg("-K")
        .arg("-");
    if insecure_tls {
        cmd.arg("-k");
    }
    cmd.arg("--").arg(url);
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("{label} curl spawn failed: {e}"))?;

    write_curl_headers(&mut child, headers, label)?;

    let output = child
        .wait_with_output()
        .map_err(|e| format!("{label} curl wait failed: {e}"))?;

    if !output.status.success() {
        let _ = fs::remove_file(&tmp_path);
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if stderr.is_empty() {
            format!("{label} curl failed ({})", output.status)
        } else {
            format!("{label}: {stderr}")
        });
    }

    let status_str = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let status: u16 = status_str
        .parse()
        .map_err(|_| {
            let _ = fs::remove_file(&tmp_path);
            format!("{label} returned invalid HTTP status '{status_str}'")
        })?;

    if !(200..300).contains(&status) {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!("{label} HTTP {status}"));
    }

    fs::rename(&tmp_path, dest_path).map_err(|e| {
        let _ = fs::remove_file(&tmp_path);
        format!("{label} failed to save {}: {e}", dest_path.display())
    })
}
