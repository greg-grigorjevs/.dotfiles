use ratatui::style::Color;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::types::{AgentState, BuildResult, JenkinsBuildInfo, PullRequestInfo, TaskRecord};
use crate::ui::theme;

pub fn format_relative_time(timestamp_ms: Option<i64>, now_ms_val: i64) -> String {
    let Some(ts) = timestamp_ms else {
        return "never".to_string();
    };
    if ts <= 0 {
        return "never".to_string();
    }
    let diff_sec = ((now_ms_val - ts) / 1000).max(0);
    if diff_sec < 5 {
        return "now".to_string();
    }
    if diff_sec < 60 {
        return format!("{diff_sec}s ago");
    }
    let diff_min = diff_sec / 60;
    if diff_min < 60 {
        return format!("{diff_min}m ago");
    }
    let diff_hr = diff_min / 60;
    if diff_hr < 24 {
        return format!("{diff_hr}h ago");
    }
    let diff_days = diff_hr / 24;
    format!("{diff_days}d ago")
}

pub fn normalize_single_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn truncate(text: &str, max_len: usize) -> String {
    if max_len == 0 {
        return String::new();
    }
    let single_line = normalize_single_line(text);
    if single_line.chars().count() <= max_len {
        return single_line;
    }
    if max_len == 1 {
        return "…".to_string();
    }
    let prefix: String = single_line.chars().take(max_len - 1).collect();
    format!("{prefix}…")
}

pub fn truncate_width(text: &str, max_width: usize) -> String {
    if max_width == 0 {
        return String::new();
    }
    let single_line = normalize_single_line(text);
    if single_line.width() <= max_width {
        return single_line;
    }
    if max_width == 1 {
        return "…".to_string();
    }
    let mut out = String::new();
    let mut used = 0usize;
    let limit = max_width - 1;
    for ch in single_line.chars() {
        let w = ch.width().unwrap_or(0);
        if used + w > limit {
            break;
        }
        out.push(ch);
        used += w;
    }
    out.push('…');
    out
}

pub fn agent_state_color(state: Option<AgentState>) -> Color {
    match state {
        Some(AgentState::Blocked | AgentState::Error) => theme::RED,
        Some(AgentState::Working) => theme::GREEN,
        Some(AgentState::Done) => theme::CYAN,
        Some(AgentState::Idle) => theme::MUTED,
        None => theme::DIM,
    }
}

pub fn build_result_color(result: BuildResult) -> Color {
    match result {
        BuildResult::Success => theme::GREEN,
        BuildResult::Failure => theme::RED,
        BuildResult::Unstable => theme::ORANGE,
        BuildResult::Building => theme::YELLOW,
        BuildResult::Aborted | BuildResult::Unknown => theme::MUTED,
    }
}

pub fn task_marker(task: &TaskRecord) -> (&'static str, Color) {
    if matches!(
        task.highest_agent_state,
        Some(AgentState::Blocked | AgentState::Error)
    ) {
        return ("!", theme::RED);
    }
    if !task.unread_comments.is_empty() || task.status_changed {
        return ("●", theme::YELLOW);
    }
    if task.has_pending_review || task.has_needs_work || task.has_failed_build {
        return ("◆", theme::ORANGE);
    }
    if !task.sessions.is_empty() || task.highest_agent_state == Some(AgentState::Working) {
        return ("▸", theme::GREEN);
    }
    ("·", theme::DIM)
}

pub fn ci_summary_badge(builds: &[JenkinsBuildInfo]) -> Option<(&'static str, Color)> {
    if builds.is_empty() {
        return None;
    }
    if builds.iter().any(|b| b.result == BuildResult::Failure) {
        return Some(("CI✗", theme::RED));
    }
    if builds.iter().any(|b| b.result == BuildResult::Unstable) {
        return Some(("CI!", theme::ORANGE));
    }
    if builds
        .iter()
        .any(|b| b.building || b.result == BuildResult::Building)
    {
        return Some(("CI…", theme::YELLOW));
    }
    if builds.iter().all(|b| b.result == BuildResult::Success) {
        return Some(("CI✓", theme::GREEN));
    }
    Some(("CI", theme::MUTED))
}

pub fn pr_summary_badge(prs: &[PullRequestInfo]) -> Option<(&'static str, Color)> {
    use crate::types::ReviewStatus;
    if prs.is_empty() {
        return None;
    }
    if prs
        .iter()
        .any(|pr| pr.is_reviewer && pr.my_review_status == Some(ReviewStatus::Unapproved))
    {
        return Some(("REV", theme::ORANGE));
    }
    if prs.iter().any(|pr| pr.is_author && pr.needs_work > 0) {
        return Some(("NW", theme::RED));
    }
    if prs
        .iter()
        .all(|pr| pr.approvals > 0 && pr.needs_work == 0)
    {
        return Some(("PR✓", theme::GREEN));
    }
    Some(("PR", theme::CYAN))
}
