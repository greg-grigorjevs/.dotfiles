use std::sync::OnceLock;

use regex::Regex;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedBranch {
    pub ticket_key: String,
    pub version: Option<String>,
    pub normalized_branch: String,
}

fn branch_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)^(?:feature/)?(ZBX-\d+|ZBXNEXT-\d+)(?:-(\d+\.\d+))?$")
            .expect("valid branch regex")
    })
}

fn key_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)\b(ZBX-\d+|ZBXNEXT-\d+)\b").expect("valid key regex"))
}

pub fn parse_ticket_branch(branch: &str) -> Option<ParsedBranch> {
    let trimmed = branch.trim();
    let caps = branch_re().captures(trimmed)?;
    let ticket_key = caps.get(1)?.as_str().to_uppercase();
    let version = caps.get(2).map(|m| m.as_str().to_string());
    let normalized_branch = match &version {
        Some(ver) => format!("{ticket_key}-{ver}"),
        None => ticket_key.clone(),
    };
    Some(ParsedBranch {
        ticket_key,
        version,
        normalized_branch,
    })
}

pub fn extract_ticket_key(text: Option<&str>) -> Option<String> {
    let raw = text?;
    let caps = key_re().captures(raw)?;
    Some(caps.get(1)?.as_str().to_uppercase())
}

pub fn normalize_branch_name(branch: &str) -> String {
    let trimmed = branch.trim();
    trimmed
        .strip_prefix("feature/")
        .unwrap_or(trimmed)
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::{extract_ticket_key, normalize_branch_name, parse_ticket_branch};

    #[test]
    fn parses_branches_and_extracts_keys() {
        let p = parse_ticket_branch("feature/zbx-27915-7.0").expect("should parse");
        assert_eq!(p.ticket_key, "ZBX-27915");
        assert_eq!(p.version.as_deref(), Some("7.0"));
        assert_eq!(p.normalized_branch, "ZBX-27915-7.0");

        let p2 = parse_ticket_branch("ZBXNEXT-1234").expect("should parse");
        assert_eq!(p2.ticket_key, "ZBXNEXT-1234");
        assert_eq!(p2.version, None);
        assert_eq!(p2.normalized_branch, "ZBXNEXT-1234");

        assert!(parse_ticket_branch("master").is_none());
        assert_eq!(
            extract_ticket_key(Some("/work/zbx/ZBX-28001-8.0")),
            Some("ZBX-28001".to_string())
        );
        assert_eq!(normalize_branch_name("feature/ZBX-1-7.0"), "ZBX-1-7.0");
    }
}
