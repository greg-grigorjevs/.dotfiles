use std::collections::HashMap;
use std::env;
use std::process::Command;
use std::sync::{Mutex, OnceLock};

fn token_cache() -> &'static Mutex<HashMap<String, String>> {
    static CACHE: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

pub struct TokenLookup<'a> {
    pub env_var: &'a str,
    pub service: &'a str,
    pub account: &'a str,
}

pub fn read_secret_token(lookup: &TokenLookup<'_>) -> Result<String, String> {
    if let Ok(from_env) = env::var(lookup.env_var) {
        let trimmed = from_env.trim();
        if !trimmed.is_empty() {
            return Ok(trimmed.to_string());
        }
    }

    let cache_key = format!("{}:{}", lookup.service, lookup.account);
    if let Ok(guard) = token_cache().lock() {
        if let Some(cached) = guard.get(&cache_key) {
            return Ok(cached.clone());
        }
    }

    let output = Command::new("/usr/bin/security")
        .args([
            "find-generic-password",
            "-s",
            lookup.service,
            "-a",
            lookup.account,
            "-w",
        ])
        .output()
        .map_err(|e| format!("Failed to run /usr/bin/security: {e}"))?;

    if !output.status.success() {
        return Err(format!(
            "Missing Keychain secret for service '{}' (account '{}')",
            lookup.service, lookup.account
        ));
    }

    let token = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if token.is_empty() {
        return Err(format!(
            "Empty Keychain secret for service '{}'",
            lookup.service
        ));
    }

    if let Ok(mut guard) = token_cache().lock() {
        guard.insert(cache_key, token.clone());
    }

    Ok(token)
}
