use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::SystemTime;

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
    RE.get_or_init(|| {
        Regex::new(r"^- (?:<span[^>]*>)?\*\*(\d{2}:\d{2})\*\*(?:</span>)? (.*)$")
            .expect("valid entry regex")
    })
}

fn strip_html_tags(text: &str) -> String {
    static TAG_RE: OnceLock<Regex> = OnceLock::new();
    let re = TAG_RE.get_or_init(|| Regex::new(r"</?(?:span|em)(?:\s[^>]*)?>").expect("tag regex"));
    re.replace_all(text, "").into_owned()
}

fn heading_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^#{1,2} ").expect("valid heading regex"))
}

fn group_heading_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^#### (.+)$").expect("valid group heading regex"))
}

fn markdown_link_label_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^\[([^\]]+)\]\([^)]+\)$").expect("valid link label regex"))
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

fn plain_context_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^\[([^\]]+)\]\s*(.*)$").expect("valid plain context regex"))
}

fn trailing_linked_context_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^(.*?)\s+\[([^\]]+)\]\(zbx-hub://[^)]+\)$")
            .expect("valid trailing link context regex")
    })
}

fn trailing_plain_context_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^(.*?)\s+\[([^\]]+)\]$").expect("valid trailing plain regex"))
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
    let rest_raw = strip_html_tags(caps.get(2)?.as_str());
    let rest = rest_raw.trim();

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
    } else if let Some(c) = plain_context_re().captures(rest) {
        (
            Some(c.get(1)?.as_str().trim().to_string()),
            c.get(2)?.as_str().trim().to_string(),
        )
    } else if let Some(c) = trailing_linked_context_re().captures(rest) {
        (
            Some(c.get(2)?.as_str().trim().to_string()),
            c.get(1)?.as_str().trim().to_string(),
        )
    } else if let Some(c) = trailing_plain_context_re().captures(rest) {
        (
            Some(c.get(2)?.as_str().trim().to_string()),
            c.get(1)?.as_str().trim().to_string(),
        )
    } else {
        (None, rest.to_string())
    };

    let summary = summary
        .strip_prefix("**")
        .and_then(|s| s.strip_suffix("**"))
        .unwrap_or(&summary)
        .trim()
        .to_string();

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
    let mut current_group: Option<String> = None;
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
        if let Some(caps) = group_heading_re().captures(trimmed_end) {
            let cleaned = strip_html_tags(caps.get(1).map(|m| m.as_str()).unwrap_or(""));
            let label = cleaned.trim();
            let group = markdown_link_label_re()
                .captures(label)
                .and_then(|c| c.get(1).map(|m| m.as_str().trim().to_string()))
                .unwrap_or_else(|| label.to_string());
            current_group = if group.is_empty() { None } else { Some(group) };
            continue;
        }
        if let Some((mut entry, mut keys)) = parse_entry_header(date, trimmed_end) {
            if entry.context.is_none() {
                if let Some(ref group) = current_group {
                    entry.context = Some(group.clone());
                    for k in extract_all_keys(group) {
                        if !keys.contains(&k) {
                            keys.push(k);
                        }
                    }
                }
            }
            results.push((keys, entry));
            continue;
        }
        if let Some(note) = trimmed_end.strip_prefix("  - ") {
            if let Some((_, last_entry)) = results.last_mut() {
                let cleaned = strip_html_tags(note);
                let cleaned = cleaned.trim();
                if !cleaned.is_empty() {
                    last_entry.notes.push(cleaned.to_string());
                }
            }
        }
    }

    results
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct FileStamp {
    modified: Option<SystemTime>,
    len: u64,
}

#[derive(Debug, Default)]
pub struct AgentLogCache {
    files: HashMap<PathBuf, (FileStamp, Vec<(Vec<String>, AgentLogEntry)>)>,
    pub by_ticket: HashMap<String, Vec<AgentLogEntry>>,
}

impl AgentLogCache {
    pub fn refresh(&mut self, vault_path: &Path) -> bool {
        let Ok(read_dir) = fs::read_dir(vault_path) else {
            if self.files.is_empty() {
                return false;
            }
            self.files.clear();
            self.by_ticket.clear();
            return true;
        };

        let mut seen = HashSet::new();
        let mut changed = false;

        for entry in read_dir.flatten() {
            let file_name = entry.file_name();
            let Some(name) = file_name.to_str() else {
                continue;
            };
            let Some(caps) = date_file_re().captures(name) else {
                continue;
            };
            let Some(date_match) = caps.get(1) else {
                continue;
            };
            let path = entry.path();
            seen.insert(path.clone());

            let Ok(meta) = entry.metadata() else {
                continue;
            };
            let stamp = FileStamp {
                modified: meta.modified().ok(),
                len: meta.len(),
            };
            if self
                .files
                .get(&path)
                .is_some_and(|(cached_stamp, _)| *cached_stamp == stamp)
            {
                continue;
            }

            let Ok(content) = fs::read_to_string(&path) else {
                continue;
            };
            let parsed = parse_daily_note(date_match.as_str(), &content);
            self.files.insert(path, (stamp, parsed));
            changed = true;
        }

        let before = self.files.len();
        self.files.retain(|path, _| seen.contains(path));
        if self.files.len() != before {
            changed = true;
        }

        if changed {
            let mut by_ticket: HashMap<String, Vec<AgentLogEntry>> = HashMap::new();
            for (_, entries) in self.files.values() {
                for (keys, log_entry) in entries {
                    for key in keys {
                        by_ticket.entry(key.clone()).or_default().push(log_entry.clone());
                    }
                }
            }
            for entries in by_ticket.values_mut() {
                entries.sort_by(|a, b| b.date.cmp(&a.date).then_with(|| b.time.cmp(&a.time)));
            }
            self.by_ticket = by_ticket;
        }

        changed
    }

    pub fn get(&self, ticket_key: &str) -> &[AgentLogEntry] {
        self.by_ticket
            .get(ticket_key)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }
}

#[cfg(test)]
mod tests {
    use super::{parse_daily_note, AgentLogCache};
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

        let mut cache = AgentLogCache::default();
        cache.refresh(&dir);
        let _ = fs::remove_dir_all(&dir);

        let entries = cache.get("ZBX-100");
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].summary, "Third");
        assert_eq!(entries[1].summary, "Second");
        assert_eq!(entries[2].summary, "First");
    }

    #[test]
    fn cache_skips_unchanged_and_tracks_updates_and_deletes() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("time")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("zbx-hub-agent-log-cache-test-{stamp}"));
        fs::create_dir_all(&dir).expect("mkdir");
        let note = dir.join("2026-12-28.md");
        fs::write(
            &note,
            "## Agent Work\n- **10:00** [ZBX-200](zbx-hub://open/ZBX-200) Initial\n",
        )
        .expect("write");

        let mut cache = AgentLogCache::default();
        assert!(cache.refresh(&dir));
        assert_eq!(cache.get("ZBX-200").len(), 1);
        assert!(!cache.refresh(&dir));

        fs::write(
            &note,
            "## Agent Work\n- **10:00** [ZBX-200](zbx-hub://open/ZBX-200) Initial\n  - *10:05* Reworked: Fixed — typo\n",
        )
        .expect("update");
        assert!(cache.refresh(&dir));
        assert_eq!(cache.get("ZBX-200")[0].notes.len(), 1);

        fs::remove_file(&note).expect("remove");
        assert!(cache.refresh(&dir));
        assert!(cache.get("ZBX-200").is_empty());

        let _ = fs::remove_dir_all(&dir);
    }
}
