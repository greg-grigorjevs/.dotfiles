use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::sync::OnceLock;

use regex::Regex;

const SECTION_HEADER: &str = "## Agent Work";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentLogEntry {
    pub date: String,
    pub time: String,
    pub context: Option<String>,
    pub summary: String,
    pub notes: Vec<String>,
}

fn date_file_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^(\d{4}-\d{2}-\d{2})\.md$").expect("valid date regex"))
}

fn entry_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^- \*\*(\d{2}:\d{2})\*\* (.*)$").expect("valid entry regex"))
}

fn heading_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^#{1,2} ").expect("valid heading regex"))
}

fn linked_context_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^\[([^\]]+)\]\(zbx-hub://[^)]+\)\s*(.*)$").expect("valid link context regex")
    })
}

fn backtick_context_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^`\[([^\]]+)\]`\s*(.*)$").expect("valid backtick context regex")
    })
}

fn key_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)\b(ZBX-\d+|ZBXNEXT-\d+)\b").expect("valid key regex"))
}

fn extract_all_keys(text: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut keys = Vec::new();
    for cap in key_re().captures_iter(text) {
        if let Some(m) = cap.get(1) {
            let key = m.as_str().to_uppercase();
            if seen.insert(key.clone()) {
                keys.push(key);
            }
        }
    }
    keys
}

fn parse_entry_header(date: &str, line: &str) -> Option<(AgentLogEntry, Vec<String>)> {
    let caps = entry_re().captures(line)?;
    let time = caps.get(1)?.as_str().to_string();
    let rest = caps.get(2)?.as_str().trim();

    let (context, summary) = if let Some(c) = linked_context_re().captures(rest) {
        (
            Some(c.get(1)?.as_str().trim().to_string()),
            c.get(2)?.as_str().trim().to_string(),
        )
    } else if let Some(c) = backtick_context_re().captures(rest) {
        (
            Some(c.get(1)?.as_str().trim().to_string()),
            c.get(2)?.as_str().trim().to_string(),
        )
    } else {
        (None, rest.to_string())
    };

    let mut keys = Vec::new();
    if let Some(ref ctx) = context {
        keys.extend(extract_all_keys(ctx));
    }
    for k in extract_all_keys(&summary) {
        if !keys.contains(&k) {
            keys.push(k);
        }
    }

    Some((
        AgentLogEntry {
            date: date.to_string(),
            time,
            context,
            summary,
            notes: Vec::new(),
        },
        keys,
    ))
}

pub fn parse_daily_note(date: &str, content: &str) -> Vec<(Vec<String>, AgentLogEntry)> {
    let mut in_section = false;
    let mut results: Vec<(Vec<String>, AgentLogEntry)> = Vec::new();

    for raw_line in content.lines() {
        let trimmed_end = raw_line.trim_end();
        if !in_section {
            if trimmed_end == SECTION_HEADER {
                in_section = true;
            }
            continue;
        }
        if heading_re().is_match(trimmed_end) {
            break;
        }
        if let Some((entry, keys)) = parse_entry_header(date, trimmed_end) {
            results.push((keys, entry));
            continue;
        }
        if let Some(note) = trimmed_end.strip_prefix("  - ") {
            if let Some((_, last_entry)) = results.last_mut() {
                let cleaned = note.trim();
                if !cleaned.is_empty() {
                    last_entry.notes.push(cleaned.to_string());
                }
            }
        }
    }

    results
}

pub fn load_agent_logs(vault_path: &Path) -> HashMap<String, Vec<AgentLogEntry>> {
    let mut by_ticket: HashMap<String, Vec<AgentLogEntry>> = HashMap::new();
    let Ok(read_dir) = fs::read_dir(vault_path) else {
        return by_ticket;
    };

    let mut date_files: Vec<(String, std::path::PathBuf)> = Vec::new();
    for entry in read_dir.flatten() {
        let file_name = entry.file_name();
        let Some(name) = file_name.to_str() else {
            continue;
        };
        if let Some(caps) = date_file_re().captures(name) {
            if let Some(date) = caps.get(1) {
                date_files.push((date.as_str().to_string(), entry.path()));
            }
        }
    }

    for (date, path) in date_files {
        let Ok(content) = fs::read_to_string(&path) else {
            continue;
        };
        for (keys, log_entry) in parse_daily_note(&date, &content) {
            for key in keys {
                by_ticket.entry(key).or_default().push(log_entry.clone());
            }
        }
    }

    for entries in by_ticket.values_mut() {
        entries.sort_by(|a, b| b.date.cmp(&a.date).then_with(|| b.time.cmp(&a.time)));
    }

    by_ticket
}

#[cfg(test)]
mod tests {
    use super::{load_agent_logs, parse_daily_note};
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn parses_linked_and_plain_entries_with_notes() {
        let md = "\
- [ ] some todo

## Agent Work
- **14:10** [ZBX-27915-7.0](zbx-hub://open/ZBX-27915) Fixed item check
  - Kept backwards compatibility
  - *15:20* Reworked: Adjusted edge case — empty value crashed
- **15:30** `[dotfiles]` Tweaked config
- **16:00** Mentions ZBXNEXT-1234 in summary

## Notes
- **17:00** [ZBX-99999](zbx-hub://open/ZBX-99999) Should be ignored
";
        let parsed = parse_daily_note("2026-12-28", md);
        assert_eq!(parsed.len(), 3);
        assert_eq!(parsed[0].0, vec!["ZBX-27915"]);
        assert_eq!(parsed[0].1.context.as_deref(), Some("ZBX-27915-7.0"));
        assert_eq!(parsed[0].1.summary, "Fixed item check");
        assert_eq!(parsed[0].1.notes.len(), 2);

        assert!(parsed[1].0.is_empty());
        assert_eq!(parsed[2].0, vec!["ZBXNEXT-1234"]);
    }

    #[test]
    fn loads_and_sorts_newest_first() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("time")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("zbx-hub-agent-log-test-{stamp}"));
        fs::create_dir_all(&dir).expect("mkdir");
        fs::write(
            dir.join("2026-12-27.md"),
            "## Agent Work\n- **09:00** [ZBX-100](zbx-hub://open/ZBX-100) First\n",
        )
        .expect("write");
        fs::write(
            dir.join("2026-12-28.md"),
            "## Agent Work\n- **10:00** [ZBX-100](zbx-hub://open/ZBX-100) Second\n- **14:00** [ZBX-100](zbx-hub://open/ZBX-100) Third\n",
        )
        .expect("write");

        let logs = load_agent_logs(&dir);
        let _ = fs::remove_dir_all(&dir);

        let entries = logs.get("ZBX-100").expect("entries");
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].summary, "Third");
        assert_eq!(entries[1].summary, "Second");
        assert_eq!(entries[2].summary, "First");
    }
}
