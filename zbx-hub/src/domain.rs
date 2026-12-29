use std::cmp::Ordering;
use std::collections::{BTreeSet, HashMap};

use crate::config::HubConfig;
use crate::ticket_key::normalize_branch_name;
use crate::types::{
    parse_iso_ms, AgentState, AgentStatus, BuildResult, JenkinsBuildInfo, PullRequestInfo,
    ReadState, ReviewStatus, TaskRecord, Ticket, TicketComment, TicketRelation, WorkspaceSession,
    WorktreeInfo,
};

fn compare_comment_ids(a: &str, b: &str) -> Ordering {
    if let (Ok(num_a), Ok(num_b)) = (a.parse::<f64>(), b.parse::<f64>()) {
        if num_a.is_finite() && num_b.is_finite() {
            return num_a.partial_cmp(&num_b).unwrap_or(Ordering::Equal);
        }
    }
    a.cmp(b)
}

fn compute_unread_comments(
    comments: &[TicketComment],
    read_state: Option<&ReadState>,
    jira_user: &str,
) -> Vec<TicketComment> {
    let Some(rs) = read_state else {
        return Vec::new();
    };
    let user_lower = jira_user.to_lowercase();

    comments
        .iter()
        .filter(|comment| {
            if comment.author.to_lowercase() == user_lower {
                return false;
            }
            if let Some(last_ms) = rs.last_seen_comment_created_ms {
                if comment.created_ms > last_ms {
                    return true;
                }
                if comment.created_ms == last_ms {
                    if let Some(last_id) = rs.last_seen_comment_id.as_deref() {
                        return compare_comment_ids(&comment.id, last_id) == Ordering::Greater;
                    }
                }
                return false;
            }
            if let Some(last_id) = rs.last_seen_comment_id.as_deref() {
                return compare_comment_ids(&comment.id, last_id) == Ordering::Greater;
            }
            true
        })
        .cloned()
        .collect()
}

fn compute_attention_priority(
    highest_agent_state: Option<AgentState>,
    unread_count: usize,
    status_changed: bool,
    has_pending_review: bool,
    has_needs_work: bool,
    has_failed_build: bool,
    sessions_count: usize,
    worktrees_count: usize,
    is_assigned: bool,
    status: &str,
) -> i32 {
    if matches!(
        highest_agent_state,
        Some(AgentState::Blocked | AgentState::Error)
    ) {
        return 100;
    }
    if unread_count > 0 || status_changed {
        return 85;
    }
    if has_pending_review || has_needs_work || has_failed_build {
        return 70;
    }
    if sessions_count > 0 || highest_agent_state == Some(AgentState::Working) {
        return 55;
    }
    if worktrees_count > 0 {
        return 40;
    }
    if is_assigned && status.to_lowercase() != "closed" {
        return 25;
    }
    10
}

pub struct BuildTasksInput<'a> {
    pub tickets: &'a [Ticket],
    pub worktrees: &'a [WorktreeInfo],
    pub pull_requests: &'a [PullRequestInfo],
    pub jenkins_builds: &'a [JenkinsBuildInfo],
    pub sessions: &'a [WorkspaceSession],
    pub agents: &'a [AgentStatus],
    pub read_states: &'a HashMap<String, ReadState>,
    pub config: &'a HubConfig,
}

pub fn build_tasks(input: BuildTasksInput<'_>) -> Vec<TaskRecord> {
    let mut keys = BTreeSet::<String>::new();
    let mut ticket_by_key = HashMap::<String, &Ticket>::new();
    let mut worktrees_by_key = HashMap::<String, Vec<WorktreeInfo>>::new();
    let mut prs_by_key = HashMap::<String, Vec<PullRequestInfo>>::new();
    let mut builds_by_key = HashMap::<String, Vec<JenkinsBuildInfo>>::new();
    let mut sessions_by_key = HashMap::<String, Vec<WorkspaceSession>>::new();
    let mut agents_by_key = HashMap::<String, Vec<AgentStatus>>::new();

    for t in input.tickets {
        keys.insert(t.key.clone());
        ticket_by_key.insert(t.key.clone(), t);
    }

    let mut cwd_to_key = HashMap::<String, String>::new();
    let mut branch_to_key = HashMap::<String, String>::new();

    for wt in input.worktrees {
        keys.insert(wt.ticket_key.clone());
        cwd_to_key.insert(wt.path.clone(), wt.ticket_key.clone());
        branch_to_key.insert(normalize_branch_name(&wt.branch), wt.ticket_key.clone());
        worktrees_by_key
            .entry(wt.ticket_key.clone())
            .or_default()
            .push(wt.clone());
    }

    for pr in input.pull_requests {
        let key = pr
            .ticket_key
            .clone()
            .unwrap_or_else(|| format!("PR-{}", pr.id));
        keys.insert(key.clone());
        if let Some(tk) = pr.ticket_key.as_ref() {
            branch_to_key.insert(normalize_branch_name(&pr.from_branch), tk.clone());
        }
        prs_by_key.entry(key).or_default().push(pr.clone());
    }

    for build in input.jenkins_builds {
        let key = build
            .ticket_key
            .clone()
            .or_else(|| branch_to_key.get(&build.branch).cloned());
        let Some(key) = key else {
            continue;
        };
        builds_by_key.entry(key).or_default().push(build.clone());
    }

    for session in input.sessions {
        let key = session
            .ticket_key
            .clone()
            .or_else(|| cwd_to_key.get(&session.cwd).cloned());
        let Some(key) = key else {
            continue;
        };
        keys.insert(key.clone());
        sessions_by_key
            .entry(key)
            .or_default()
            .push(session.clone());
    }

    for agent in input.agents {
        let key = agent
            .ticket_key
            .clone()
            .or_else(|| cwd_to_key.get(&agent.cwd).cloned());
        let Some(key) = key else {
            continue;
        };
        keys.insert(key.clone());
        agents_by_key.entry(key).or_default().push(agent.clone());
    }

    let mut tasks = Vec::with_capacity(keys.len());

    for key in keys {
        let ticket = ticket_by_key.get(&key).copied().cloned();
        let mut worktrees = worktrees_by_key.remove(&key).unwrap_or_default();
        let pull_requests = prs_by_key.remove(&key).unwrap_or_default();
        let jenkins_builds = builds_by_key.remove(&key).unwrap_or_default();
        let sessions = sessions_by_key.remove(&key).unwrap_or_default();
        let agents = agents_by_key.remove(&key).unwrap_or_default();
        let read_state = input.read_states.get(&key);

        worktrees.sort_by(|a, b| a.branch.cmp(&b.branch));

        let mut relations = Vec::new();
        if ticket.as_ref().is_some_and(|t| t.is_assigned) {
            relations.push(TicketRelation::Assigned);
        }
        if ticket.as_ref().is_some_and(|t| t.is_watched) {
            relations.push(TicketRelation::Watched);
        }
        if pull_requests.iter().any(|pr| pr.is_reviewer) {
            relations.push(TicketRelation::Review);
        }
        if !worktrees.is_empty() {
            relations.push(TicketRelation::Local);
        }

        let status = ticket
            .as_ref()
            .map(|t| t.status.clone())
            .unwrap_or_else(|| {
                if !pull_requests.is_empty() {
                    "PR Open".to_string()
                } else {
                    "Local".to_string()
                }
            });

        let summary = ticket
            .as_ref()
            .map(|t| t.summary.as_str())
            .filter(|s| !s.is_empty())
            .or_else(|| {
                pull_requests
                    .first()
                    .map(|p| p.title.as_str())
                    .filter(|s| !s.is_empty())
            })
            .or_else(|| {
                worktrees
                    .first()
                    .map(|w| w.branch.as_str())
                    .filter(|s| !s.is_empty())
            })
            .unwrap_or(&key)
            .to_string();

        let unread_comments = ticket
            .as_ref()
            .map(|t| compute_unread_comments(&t.comments, read_state, &input.config.jira_user))
            .unwrap_or_default();

        let status_changed = ticket.is_some()
            && read_state
                .and_then(|rs| rs.last_seen_status.as_deref())
                .is_some_and(|last| last != status);

        let pr_updated = read_state
            .and_then(|rs| rs.last_seen_pr_updated)
            .is_some_and(|last| pull_requests.iter().any(|pr| pr.updated_date > last));

        let has_pending_review = pull_requests
            .iter()
            .any(|pr| pr.is_reviewer && pr.my_review_status == Some(ReviewStatus::Unapproved));
        let has_needs_work = pull_requests
            .iter()
            .any(|pr| pr.is_author && pr.needs_work > 0);
        let has_failed_build = jenkins_builds
            .iter()
            .any(|b| matches!(b.result, BuildResult::Failure | BuildResult::Unstable));

        let mut highest_agent_state: Option<AgentState> = None;
        let mut best_prio = 0u8;
        for agent in &agents {
            let p = agent.state.priority();
            if p > best_prio {
                best_prio = p;
                highest_agent_state = Some(agent.state);
            }
        }

        let needs_attention = matches!(
            highest_agent_state,
            Some(AgentState::Blocked | AgentState::Error)
        ) || !unread_comments.is_empty()
            || status_changed
            || has_pending_review
            || has_needs_work
            || has_failed_build;

        let attention_priority = compute_attention_priority(
            highest_agent_state,
            unread_comments.len(),
            status_changed,
            has_pending_review,
            has_needs_work,
            has_failed_build,
            sessions.len(),
            worktrees.len(),
            ticket.as_ref().is_some_and(|t| t.is_assigned),
            &status,
        );

        let ticket_updated_ms = ticket
            .as_ref()
            .map(|t| parse_iso_ms(&t.updated_at))
            .unwrap_or(0);
        let pr_updated_ms = pull_requests
            .iter()
            .map(|pr| pr.updated_date)
            .max()
            .unwrap_or(0);
        let updated_at_ms = ticket_updated_ms.max(pr_updated_ms);

        let user_lower = input.config.jira_user.to_lowercase();
        let last_interacted_ms = read_state
            .and_then(|rs| rs.last_interacted_at)
            .unwrap_or(0);
        let last_commit_ms = worktrees
            .iter()
            .map(|wt| wt.last_commit_at_ms)
            .max()
            .unwrap_or(0);
        let last_agent_ms = agents.iter().map(|a| a.updated_at).max().unwrap_or(0);
        let last_self_comment_ms = ticket
            .as_ref()
            .and_then(|t| {
                t.comments
                    .iter()
                    .filter(|c| !user_lower.is_empty() && c.author.to_lowercase() == user_lower)
                    .map(|c| c.created_ms)
                    .max()
            })
            .unwrap_or(0);
        let last_self_changelog_ms = ticket
            .as_ref()
            .and_then(|t| {
                t.changelog
                    .iter()
                    .filter(|c| !user_lower.is_empty() && c.author.to_lowercase() == user_lower)
                    .map(|c| c.created_ms)
                    .max()
            })
            .unwrap_or(0);
        let last_authored_pr_ms = pull_requests
            .iter()
            .filter(|pr| pr.is_author)
            .map(|pr| pr.updated_date)
            .max()
            .unwrap_or(0);
        let last_worked_at_ms = last_interacted_ms
            .max(last_commit_ms)
            .max(last_agent_ms)
            .max(last_self_comment_ms)
            .max(last_self_changelog_ms)
            .max(last_authored_pr_ms);
        let is_active_work = !sessions.is_empty()
            || matches!(
                highest_agent_state,
                Some(AgentState::Working | AgentState::Blocked | AgentState::Error)
            )
            || worktrees
                .iter()
                .any(|wt| wt.dirty_files > 0 || wt.untracked_files > 0);

        let jira_url = if key.starts_with("PR-") {
            pull_requests
                .first()
                .map(|pr| pr.url.clone())
                .unwrap_or_else(|| input.config.bitbucket_url.clone())
        } else {
            format!(
                "{}/browse/{}",
                input.config.jira_url,
                urlencoding::encode(&key)
            )
        };

        let issue_type = ticket
            .as_ref()
            .map(|t| t.issue_type.clone())
            .unwrap_or_else(|| {
                if key.starts_with("PR-") {
                    "Pull Request".to_string()
                } else {
                    String::new()
                }
            });

        let priority = ticket
            .as_ref()
            .map(|t| t.priority.clone())
            .unwrap_or_default();
        let assignee = ticket
            .as_ref()
            .map(|t| t.assignee.clone())
            .unwrap_or_default();
        let fix_versions = ticket
            .as_ref()
            .map(|t| t.fix_versions.clone())
            .unwrap_or_default();
        let affected_versions = ticket
            .as_ref()
            .map(|t| t.affected_versions.clone())
            .unwrap_or_default();
        let previous_seen_status = if status_changed {
            read_state.and_then(|rs| rs.last_seen_status.clone())
        } else {
            None
        };

        tasks.push(TaskRecord {
            key,
            summary,
            status,
            issue_type,
            priority,
            assignee,
            fix_versions,
            affected_versions,
            relations,
            jira_url,
            ticket,
            worktrees,
            pull_requests,
            jenkins_builds,
            sessions,
            agents,
            unread_comments,
            status_changed,
            previous_seen_status,
            pr_updated,
            has_pending_review,
            has_needs_work,
            has_failed_build,
            highest_agent_state,
            needs_attention,
            attention_priority,
            updated_at_ms,
            last_worked_at_ms,
            is_active_work,
        });
    }

    tasks.sort_by(|a, b| {
        b.attention_priority
            .cmp(&a.attention_priority)
            .then_with(|| b.updated_at_ms.cmp(&a.updated_at_ms))
            .then_with(|| a.key.cmp(&b.key))
    });

    tasks
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use crate::config::load_config_from_env;
    use crate::types::{
        AgentSource, AgentState, AgentStatus, BuildResult, JenkinsBuildInfo, JenkinsJobName,
        PullRequestInfo, ReadState, ReviewStatus, Ticket, TicketRelation, WorkspaceSession,
        WorktreeInfo,
    };

    use super::{build_tasks, BuildTasksInput};

    #[test]
    fn groups_multi_version_worktrees_prs_jenkins_sessions_and_agents_under_one_ticket() {
        let config = load_config_from_env(&HashMap::new());
        let tickets = vec![
            Ticket {
                key: "ZBX-27000".to_string(),
                summary: "Assigned idle ticket".to_string(),
                status: "Open".to_string(),
                issue_type: "Problem report".to_string(),
                priority: "Minor".to_string(),
                assignee: "ggrigorjevs".to_string(),
                fix_versions: vec!["7.0".to_string()],
                affected_versions: Vec::new(),
                is_assigned: true,
                is_watched: false,
                created_at: "2026-12-10T10:00:00Z".to_string(),
                updated_at: "2026-12-18T10:00:00Z".to_string(),
                details_updated_at: Some("2026-12-18T10:00:00Z".to_string()),
                description: String::new(),
                comments: Vec::new(),
                changelog: Vec::new(),
                attachments: Vec::new(),
                synced_at: 1000,
            },
            Ticket {
                key: "ZBX-27001".to_string(),
                summary: "Blocked agent ticket".to_string(),
                status: "In Progress".to_string(),
                issue_type: "Problem report".to_string(),
                priority: "Major".to_string(),
                assignee: "ggrigorjevs".to_string(),
                fix_versions: vec!["7.0".to_string(), "8.0".to_string()],
                affected_versions: Vec::new(),
                is_assigned: true,
                is_watched: false,
                created_at: "2026-12-10T10:00:00Z".to_string(),
                updated_at: "2026-12-17T10:00:00Z".to_string(),
                details_updated_at: Some("2026-12-17T10:00:00Z".to_string()),
                description: String::new(),
                comments: Vec::new(),
                changelog: Vec::new(),
                attachments: Vec::new(),
                synced_at: 1000,
            },
        ];

        let worktrees = vec![
            WorktreeInfo {
                path: "/work/ZBX-27001-7.0".to_string(),
                branch: "ZBX-27001-7.0".to_string(),
                ticket_key: "ZBX-27001".to_string(),
                version: Some("7.0".to_string()),
                dirty_files: 2,
                untracked_files: 1,
                ahead: 1,
                behind: 0,
                diff_stat: "1 file changed".to_string(),
                head_sha: "11111111".to_string(),
                last_commit_at_ms: 0,
            },
            WorktreeInfo {
                path: "/work/ZBX-27001-8.0".to_string(),
                branch: "ZBX-27001-8.0".to_string(),
                ticket_key: "ZBX-27001".to_string(),
                version: Some("8.0".to_string()),
                dirty_files: 0,
                untracked_files: 0,
                ahead: 0,
                behind: 0,
                diff_stat: String::new(),
                head_sha: "22222222".to_string(),
                last_commit_at_ms: 0,
            },
        ];

        let pull_requests = vec![PullRequestInfo {
            id: 42,
            title: "ZBX-27002 Fix something".to_string(),
            url: "https://git.zabbix.com/projects/ZBX/repos/zabbix/pull-requests/42".to_string(),
            ticket_key: Some("ZBX-27002".to_string()),
            from_branch: "feature/ZBX-27002-7.0".to_string(),
            to_branch: "release/7.0".to_string(),
            author: "teammate".to_string(),
            is_author: false,
            is_reviewer: true,
            my_review_status: Some(ReviewStatus::Unapproved),
            approvals: 0,
            needs_work: 0,
            comment_count: 2,
            open_task_count: 0,
            updated_date: 5000,
        }];

        let jenkins_builds = vec![JenkinsBuildInfo {
            branch: "ZBX-27001-7.0".to_string(),
            ticket_key: Some("ZBX-27001".to_string()),
            job: JenkinsJobName::FrontendPhpunit,
            build_number: 901,
            building: false,
            result: BuildResult::Failure,
            timestamp: 4000,
            url: "https://ci.zabbix.lan/job/zabbix-dev/job/frontend-phpunit/901/".to_string(),
        }];

        let sessions = vec![WorkspaceSession {
            id: "s1".to_string(),
            name: "ZBX-27001-7_0".to_string(),
            cwd: "/work/ZBX-27001-7.0".to_string(),
            status: Some(AgentState::Blocked),
            tabs: 2,
            panes: 3,
            ticket_key: Some("ZBX-27001".to_string()),
        }];

        let agents = vec![AgentStatus {
            agent: "opencode".to_string(),
            cwd: "/work/ZBX-27001-7.0".to_string(),
            ticket_key: Some("ZBX-27001".to_string()),
            state: AgentState::Blocked,
            summary: "Waiting for input".to_string(),
            source: AgentSource::File,
            updated_at: 5000,
            pid: None,
        }];

        let read_states = HashMap::<String, ReadState>::new();
        let tasks = build_tasks(BuildTasksInput {
            tickets: &tickets,
            worktrees: &worktrees,
            pull_requests: &pull_requests,
            jenkins_builds: &jenkins_builds,
            sessions: &sessions,
            agents: &agents,
            read_states: &read_states,
            config: &config,
        });

        let keys: Vec<&str> = tasks.iter().map(|t| t.key.as_str()).collect();
        assert_eq!(keys, vec!["ZBX-27001", "ZBX-27002", "ZBX-27000"]);

        let blocked_task = &tasks[0];
        assert_eq!(blocked_task.worktrees.len(), 2);
        assert_eq!(blocked_task.jenkins_builds.len(), 1);
        assert!(blocked_task.has_failed_build);
        assert_eq!(blocked_task.sessions.len(), 1);
        assert_eq!(blocked_task.agents.len(), 1);
        assert_eq!(blocked_task.highest_agent_state, Some(AgentState::Blocked));

        let review_task = &tasks[1];
        assert_eq!(review_task.relations, vec![TicketRelation::Review]);
        assert!(review_task.has_pending_review);
        assert!(review_task.needs_attention);
    }

    #[test]
    fn computes_last_worked_at_from_real_work_signals_and_ignores_others_comments() {
        use crate::types::{StatusChange, TicketComment};

        let config = load_config_from_env(&HashMap::new());
        let tickets = vec![Ticket {
            key: "ZBX-29001".to_string(),
            summary: "Self vs other activity".to_string(),
            status: "In Progress".to_string(),
            issue_type: "Problem report".to_string(),
            priority: "Major".to_string(),
            assignee: config.jira_user.clone(),
            fix_versions: vec!["7.0".to_string()],
            affected_versions: Vec::new(),
            is_assigned: true,
            is_watched: false,
            created_at: "2026-12-10T10:00:00Z".to_string(),
            updated_at: "2026-12-18T10:00:00Z".to_string(),
            details_updated_at: None,
            description: String::new(),
            comments: vec![
                TicketComment {
                    id: "1".to_string(),
                    author: config.jira_user.clone(),
                    author_display_name: "Me".to_string(),
                    created: "2026-12-18T09:00:00Z".to_string(),
                    created_ms: 2_000,
                    body: "my comment".to_string(),
                },
                TicketComment {
                    id: "2".to_string(),
                    author: "other_user".to_string(),
                    author_display_name: "Other".to_string(),
                    created: "2026-12-18T10:00:00Z".to_string(),
                    created_ms: 9_000,
                    body: "other comment".to_string(),
                },
            ],
            changelog: vec![StatusChange {
                id: "c1".to_string(),
                author: config.jira_user.clone(),
                created: "2026-12-18T09:30:00Z".to_string(),
                created_ms: 3_000,
                from_status: "Open".to_string(),
                to_status: "In Progress".to_string(),
            }],
            attachments: Vec::new(),
            synced_at: 1_000,
        }];

        let mut read_states = HashMap::new();
        read_states.insert(
            "ZBX-29001".to_string(),
            ReadState {
                ticket_key: "ZBX-29001".to_string(),
                last_seen_status: Some("In Progress".to_string()),
                last_seen_comment_id: None,
                last_seen_comment_created_ms: None,
                last_seen_pr_updated: None,
                last_interacted_at: Some(4_500),
                updated_at: 4_500,
            },
        );

        let tasks = build_tasks(BuildTasksInput {
            tickets: &tickets,
            worktrees: &[],
            pull_requests: &[],
            jenkins_builds: &[],
            sessions: &[],
            agents: &[],
            read_states: &read_states,
            config: &config,
        });

        assert_eq!(tasks[0].last_worked_at_ms, 4_500);
        assert!(!tasks[0].is_active_work);
    }
}
