use crate::types::TaskRecord;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FuzzyMatchResult {
    pub matched: bool,
    pub score: i32,
}

fn is_word_separator(ch: char) -> bool {
    matches!(ch, ' ' | '-' | '_' | '.' | '/' | ':' | '[' | '(')
}

pub fn fuzzy_match(query: &str, text: &str) -> FuzzyMatchResult {
    let normalized_query: Vec<char> = query.trim().to_lowercase().chars().collect();
    if normalized_query.is_empty() {
        return FuzzyMatchResult {
            matched: true,
            score: 0,
        };
    }

    let normalized_text: Vec<char> = text.to_lowercase().chars().collect();
    if normalized_text.is_empty() {
        return FuzzyMatchResult {
            matched: false,
            score: 0,
        };
    }

    if let Some(exact_idx) = normalized_text
        .windows(normalized_query.len())
        .position(|w| w == normalized_query.as_slice())
    {
        let mut bonus: i32 = 120;
        if exact_idx == 0 {
            bonus += 40;
        } else if is_word_separator(normalized_text[exact_idx - 1]) {
            bonus += 25;
        }
        bonus -= (exact_idx as i32).min(40);
        return FuzzyMatchResult {
            matched: true,
            score: bonus,
        };
    }

    let mut query_idx = 0usize;
    let mut score: i32 = 0;
    let mut consecutive: i32 = 0;
    let mut first_match_idx: Option<usize> = None;

    for (i, &ch) in normalized_text.iter().enumerate() {
        if query_idx >= normalized_query.len() {
            break;
        }
        if ch == normalized_query[query_idx] {
            if first_match_idx.is_none() {
                first_match_idx = Some(i);
            }
            score += 10 + consecutive * 6;
            if i == 0 || is_word_separator(normalized_text[i - 1]) {
                score += 12;
            }
            consecutive += 1;
            query_idx += 1;
        } else {
            consecutive = 0;
            if query_idx > 0 {
                score -= 1;
            }
        }
    }

    if query_idx < normalized_query.len() {
        return FuzzyMatchResult {
            matched: false,
            score: 0,
        };
    }

    if let Some(first) = first_match_idx {
        if first > 0 {
            score -= (first as i32).min(20);
        }
    }

    FuzzyMatchResult {
        matched: true,
        score,
    }
}

pub fn score_task(query: &str, task: &TaskRecord) -> Option<i32> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Some(0);
    }

    let relations_text = task
        .relations
        .iter()
        .map(|r| r.as_str())
        .collect::<Vec<_>>()
        .join(" ");

    let worktrees_text = task
        .worktrees
        .iter()
        .map(|wt| format!("{} {}", wt.branch, wt.version.as_deref().unwrap_or("")))
        .collect::<Vec<_>>()
        .join(" ");

    let prs_text = task
        .pull_requests
        .iter()
        .map(|pr| format!("#{} {} {}", pr.id, pr.title, pr.author))
        .collect::<Vec<_>>()
        .join(" ");

    let agents_text = task
        .agents
        .iter()
        .map(|a| format!("{} {} {}", a.agent, a.state.as_str(), a.summary))
        .collect::<Vec<_>>()
        .join(" ");

    let sessions_text = task
        .sessions
        .iter()
        .map(|s| s.name.as_str())
        .collect::<Vec<_>>()
        .join(" ");

    let fields: [(&str, i32); 8] = [
        (&task.key, 50),
        (&task.summary, 25),
        (&task.status, 15),
        (&relations_text, 12),
        (&worktrees_text, 18),
        (&prs_text, 15),
        (&agents_text, 14),
        (&sessions_text, 12),
    ];

    let mut total_score: i32 = 0;
    for term in trimmed.split_whitespace() {
        let mut best_term_score: Option<i32> = None;
        for (text, weight) in fields {
            if text.is_empty() {
                continue;
            }
            let res = fuzzy_match(term, text);
            if res.matched {
                let weighted = res.score + weight;
                if best_term_score.map_or(true, |best| weighted > best) {
                    best_term_score = Some(weighted);
                }
            }
        }
        total_score += best_term_score?;
    }

    Some(total_score)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use crate::config::load_config_from_env;
    use crate::types::{TaskRecord, TicketRelation, WorktreeInfo};

    use super::{fuzzy_match, score_task, FuzzyMatchResult};

    fn make_task(key: &str, summary: &str, worktrees: Vec<WorktreeInfo>) -> TaskRecord {
        let config = load_config_from_env(&HashMap::new());
        TaskRecord {
            key: key.to_string(),
            summary: summary.to_string(),
            status: "In Progress".to_string(),
            issue_type: "Problem report".to_string(),
            priority: "Major".to_string(),
            assignee: config.jira_user,
            fix_versions: vec!["7.0".to_string(), "8.0".to_string()],
            affected_versions: Vec::new(),
            relations: vec![TicketRelation::Assigned, TicketRelation::Local],
            jira_url: format!("https://support.zabbix.com/browse/{key}"),
            ticket: None,
            worktrees,
            pull_requests: Vec::new(),
            jenkins_builds: Vec::new(),
            sessions: Vec::new(),
            agents: Vec::new(),
            unread_comments: Vec::new(),
            status_changed: false,
            previous_seen_status: None,
            pr_updated: false,
            has_pending_review: false,
            has_needs_work: false,
            has_failed_build: false,
            highest_agent_state: None,
            needs_attention: false,
            attention_priority: 25,
            updated_at_ms: 1000,
            last_worked_at_ms: 0,
            is_active_work: false,
        }
    }

    #[test]
    fn empty_query_matches_everything_with_score_zero() {
        assert_eq!(
            fuzzy_match("", "ZBX-27915"),
            FuzzyMatchResult {
                matched: true,
                score: 0
            }
        );
    }

    #[test]
    fn case_insensitive_substring_and_subsequence_matching() {
        let exact = fuzzy_match("widget", "Fix dashboard widget refresh");
        let subseq = fuzzy_match("fdwr", "Fix dashboard widget refresh");
        let miss = fuzzy_match("zzzz", "Fix dashboard widget refresh");

        assert!(exact.matched);
        assert!(subseq.matched);
        assert!(exact.score > subseq.score);
        assert!(!miss.matched);
    }

    #[test]
    fn prefix_match_scores_higher_than_mid_string_match() {
        let prefix = fuzzy_match("279", "27915 dashboard");
        let mid = fuzzy_match("279", "dashboard 27915");
        assert!(prefix.matched);
        assert!(mid.matched);
        assert!(prefix.score > mid.score);
    }

    #[test]
    fn matches_multi_term_queries_across_ticket_key_summary_and_branches() {
        let task = make_task(
            "ZBX-27915",
            "Fix dashboard widget refresh interval",
            vec![WorktreeInfo {
                path: "/tmp/ZBX-27915-7.0".to_string(),
                branch: "ZBX-27915-7.0".to_string(),
                ticket_key: "ZBX-27915".to_string(),
                version: Some("7.0".to_string()),
                dirty_files: 1,
                untracked_files: 0,
                ahead: 0,
                behind: 0,
                diff_stat: String::new(),
                head_sha: "abc1234".to_string(),
                last_commit_at_ms: 0,
            }],
        );

        assert!(score_task("27915 7.0", &task).is_some());
        assert!(score_task("widget progress", &task).is_some());
        assert!(score_task("nonexistent", &task).is_none());
    }

    #[test]
    fn exact_key_match_outranks_summary_only_match() {
        let by_key = make_task("ZBX-12345", "Unrelated", Vec::new());
        let by_summary = make_task("ZBX-99999", "Follow up on 12345", Vec::new());

        let score_key = score_task("12345", &by_key).expect("key match");
        let score_summary = score_task("12345", &by_summary).expect("summary match");
        assert!(score_key > score_summary);
    }
}
