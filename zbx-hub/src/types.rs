use std::time::{SystemTime, UNIX_EPOCH};

use chrono::DateTime;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TicketRelation {
    Assigned,
    Watched,
    Review,
    Local,
}

impl TicketRelation {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Assigned => "assigned",
            Self::Watched => "watched",
            Self::Review => "review",
            Self::Local => "local",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AgentState {
    Working,
    Blocked,
    Error,
    Done,
    Idle,
}

impl AgentState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Working => "working",
            Self::Blocked => "blocked",
            Self::Error => "error",
            Self::Done => "done",
            Self::Idle => "idle",
        }
    }

    pub fn priority(self) -> u8 {
        match self {
            Self::Blocked => 5,
            Self::Error => 4,
            Self::Working => 3,
            Self::Done => 2,
            Self::Idle => 1,
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "working" => Some(Self::Working),
            "blocked" => Some(Self::Blocked),
            "error" => Some(Self::Error),
            "done" => Some(Self::Done),
            "idle" => Some(Self::Idle),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ReviewStatus {
    Approved,
    NeedsWork,
    Unapproved,
}

impl ReviewStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Approved => "APPROVED",
            Self::NeedsWork => "NEEDS_WORK",
            Self::Unapproved => "UNAPPROVED",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum BuildResult {
    Success,
    Failure,
    Unstable,
    Aborted,
    Building,
    Unknown,
}

impl BuildResult {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Success => "SUCCESS",
            Self::Failure => "FAILURE",
            Self::Unstable => "UNSTABLE",
            Self::Aborted => "ABORTED",
            Self::Building => "BUILDING",
            Self::Unknown => "UNKNOWN",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum JenkinsJobName {
    #[serde(rename = "api")]
    Api,
    #[serde(rename = "frontend")]
    Frontend,
    #[serde(rename = "frontend-phpunit")]
    FrontendPhpunit,
    #[serde(rename = "syntax-check")]
    SyntaxCheck,
}

impl JenkinsJobName {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Api => "api",
            Self::Frontend => "frontend",
            Self::FrontendPhpunit => "frontend-phpunit",
            Self::SyntaxCheck => "syntax-check",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DataSource {
    Git,
    Bitbucket,
    Jira,
    Jenkins,
    Workspace,
    Agents,
}

impl DataSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Git => "git",
            Self::Bitbucket => "bitbucket",
            Self::Jira => "jira",
            Self::Jenkins => "jenkins",
            Self::Workspace => "workspace",
            Self::Agents => "agents",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "git" => Some(Self::Git),
            "bitbucket" => Some(Self::Bitbucket),
            "jira" => Some(Self::Jira),
            "jenkins" => Some(Self::Jenkins),
            "workspace" => Some(Self::Workspace),
            "agents" => Some(Self::Agents),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AgentSource {
    File,
    Workspace,
    Process,
}

impl AgentSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::File => "file",
            Self::Workspace => "workspace",
            Self::Process => "process",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TicketComment {
    pub id: String,
    pub author: String,
    pub author_display_name: String,
    pub created: String,
    pub created_ms: i64,
    pub body: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusChange {
    pub id: String,
    pub author: String,
    pub created: String,
    pub created_ms: i64,
    pub from_status: String,
    pub to_status: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TicketAttachment {
    pub id: String,
    pub filename: String,
    pub mime_type: String,
    pub size: u64,
    pub content_url: String,
    pub author: String,
    pub created: String,
    pub created_ms: i64,
}

impl TicketAttachment {
    pub fn is_image(&self) -> bool {
        let mime = self.mime_type.to_lowercase();
        if mime.starts_with("image/") {
            return true;
        }
        let lower = self.filename.to_lowercase();
        [".png", ".jpg", ".jpeg", ".gif", ".webp", ".bmp", ".svg", ".heic", ".tiff"]
            .iter()
            .any(|ext| lower.ends_with(ext))
    }

    pub fn is_video(&self) -> bool {
        let mime = self.mime_type.to_lowercase();
        if mime.starts_with("video/") {
            return true;
        }
        let lower = self.filename.to_lowercase();
        [".mp4", ".mov", ".webm", ".mkv", ".avi", ".m4v"]
            .iter()
            .any(|ext| lower.ends_with(ext))
    }

    pub fn is_audio(&self) -> bool {
        let mime = self.mime_type.to_lowercase();
        if mime.starts_with("audio/") {
            return true;
        }
        let lower = self.filename.to_lowercase();
        [".mp3", ".wav", ".m4a", ".ogg", ".flac", ".aac"]
            .iter()
            .any(|ext| lower.ends_with(ext))
    }

    pub fn is_pdf(&self) -> bool {
        self.mime_type.eq_ignore_ascii_case("application/pdf")
            || self.filename.to_lowercase().ends_with(".pdf")
    }

    pub fn is_media(&self) -> bool {
        self.is_image() || self.is_video() || self.is_pdf()
    }

    pub fn kind_label(&self) -> &'static str {
        if self.is_image() {
            "IMG"
        } else if self.is_video() {
            "VID"
        } else if self.is_audio() {
            "AUD"
        } else if self.is_pdf() {
            "PDF"
        } else {
            "FILE"
        }
    }

    pub fn format_size(&self) -> String {
        const KB: f64 = 1024.0;
        const MB: f64 = KB * 1024.0;
        let b = self.size as f64;
        if b >= MB {
            format!("{:.1} MB", b / MB)
        } else if b >= KB {
            format!("{:.0} KB", b / KB)
        } else {
            format!("{} B", self.size)
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Ticket {
    pub key: String,
    pub summary: String,
    pub status: String,
    pub issue_type: String,
    pub priority: String,
    pub assignee: String,
    pub fix_versions: Vec<String>,
    #[serde(default)]
    pub affected_versions: Vec<String>,
    pub is_assigned: bool,
    pub is_watched: bool,
    #[serde(default)]
    pub created_at: String,
    pub updated_at: String,
    pub details_updated_at: Option<String>,
    pub description: String,
    pub comments: Vec<TicketComment>,
    pub changelog: Vec<StatusChange>,
    #[serde(default)]
    pub attachments: Vec<TicketAttachment>,
    pub synced_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorktreeInfo {
    pub path: String,
    pub branch: String,
    pub ticket_key: String,
    pub version: Option<String>,
    pub dirty_files: usize,
    pub untracked_files: usize,
    pub ahead: usize,
    pub behind: usize,
    pub diff_stat: String,
    pub head_sha: String,
    #[serde(default)]
    pub last_commit_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PullRequestInfo {
    pub id: i64,
    pub title: String,
    pub url: String,
    pub ticket_key: Option<String>,
    pub from_branch: String,
    pub to_branch: String,
    pub author: String,
    pub is_author: bool,
    pub is_reviewer: bool,
    pub my_review_status: Option<ReviewStatus>,
    pub approvals: usize,
    pub needs_work: usize,
    pub comment_count: usize,
    pub open_task_count: usize,
    pub updated_date: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JenkinsBuildInfo {
    pub branch: String,
    pub ticket_key: Option<String>,
    pub job: JenkinsJobName,
    pub build_number: i64,
    pub building: bool,
    pub result: BuildResult,
    pub timestamp: i64,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceSession {
    pub id: String,
    pub name: String,
    pub cwd: String,
    pub status: Option<AgentState>,
    pub tabs: usize,
    pub panes: usize,
    pub ticket_key: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentStatus {
    pub agent: String,
    pub cwd: String,
    pub ticket_key: Option<String>,
    pub state: AgentState,
    pub summary: String,
    pub source: AgentSource,
    pub updated_at: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pid: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceSyncStatus {
    pub source: DataSource,
    pub ok: bool,
    pub error: Option<String>,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadState {
    pub ticket_key: String,
    pub last_seen_status: Option<String>,
    pub last_seen_comment_id: Option<String>,
    pub last_seen_comment_created_ms: Option<i64>,
    pub last_seen_pr_updated: Option<i64>,
    #[serde(default)]
    pub last_interacted_at: Option<i64>,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskRecord {
    pub key: String,
    pub summary: String,
    pub status: String,
    pub issue_type: String,
    pub priority: String,
    pub assignee: String,
    pub fix_versions: Vec<String>,
    #[serde(default)]
    pub affected_versions: Vec<String>,
    pub relations: Vec<TicketRelation>,
    pub jira_url: String,
    pub ticket: Option<Ticket>,
    pub worktrees: Vec<WorktreeInfo>,
    pub pull_requests: Vec<PullRequestInfo>,
    pub jenkins_builds: Vec<JenkinsBuildInfo>,
    pub sessions: Vec<WorkspaceSession>,
    pub agents: Vec<AgentStatus>,
    pub unread_comments: Vec<TicketComment>,
    pub status_changed: bool,
    pub previous_seen_status: Option<String>,
    pub pr_updated: bool,
    pub has_pending_review: bool,
    pub has_needs_work: bool,
    pub has_failed_build: bool,
    pub highest_agent_state: Option<AgentState>,
    pub needs_attention: bool,
    pub attention_priority: i32,
    pub updated_at_ms: i64,
    #[serde(default)]
    pub last_worked_at_ms: i64,
    #[serde(default)]
    pub is_active_work: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HubSnapshot {
    pub generated_at: i64,
    pub last_sync_at: Option<i64>,
    pub sync_statuses: Vec<SourceSyncStatus>,
    pub tasks: Vec<TaskRecord>,
}

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Parse ISO-8601 timestamps including Jira's `+0200` offset format.
pub fn parse_iso_ms(raw: &str) -> i64 {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return 0;
    }
    if let Ok(dt) = DateTime::parse_from_rfc3339(trimmed) {
        return dt.timestamp_millis();
    }
    if let Ok(dt) = DateTime::parse_from_str(trimmed, "%Y-%m-%dT%H:%M:%S%.f%z") {
        return dt.timestamp_millis();
    }
    if let Ok(dt) = DateTime::parse_from_str(trimmed, "%Y-%m-%dT%H:%M:%S%z") {
        return dt.timestamp_millis();
    }
    0
}

#[cfg(test)]
mod tests {
    use super::parse_iso_ms;

    #[test]
    fn parses_jira_and_rfc3339_timestamps() {
        let jira_ms = parse_iso_ms("2026-12-18T15:53:35.000+0200");
        let utc_ms = parse_iso_ms("2026-12-18T13:53:35Z");
        assert_eq!(jira_ms, utc_ms);
        assert!(jira_ms > 0);
        assert_eq!(parse_iso_ms(""), 0);
        assert_eq!(parse_iso_ms("not-a-date"), 0);
    }
}
