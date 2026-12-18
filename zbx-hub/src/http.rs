use std::io::Write;
use std::process::{Command, Stdio};

use serde_json::Value;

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
