use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;
use std::thread;

use regex::Regex;
use serde_json::Value;
use url::Url;

use crate::config::HubConfig;
use crate::http::get_json;
use crate::keychain::{read_secret_token, TokenLookup};
use crate::sync::map_limited;
use crate::types::{now_ms, parse_iso_ms, StatusChange, Ticket, TicketAttachment, TicketComment};

fn as_str(val: Option<&Value>) -> &str {
    val.and_then(Value::as_str).unwrap_or("")
}

fn field_name(value: Option<&Value>) -> String {
    let Some(val) = value else {
        return String::new();
    };
    if let Some(s) = val.as_str() {
        return s.to_string();
    }
    let Some(obj) = val.as_object() else {
        return String::new();
    };
    obj.get("name")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .or_else(|| obj.get("displayName").and_then(Value::as_str).filter(|s| !s.is_empty()))
        .or_else(|| obj.get("value").and_then(Value::as_str).filter(|s| !s.is_empty()))
        .or_else(|| obj.get("key").and_then(Value::as_str))
        .unwrap_or("")
        .to_string()
}

fn clean_jira_text(raw: &str) -> String {
    static CODE_LANG_RE: OnceLock<Regex> = OnceLock::new();
    let code_lang_re = CODE_LANG_RE
        .get_or_init(|| Regex::new(r"\{code:([a-zA-Z0-9_+#-]+)(?:\|[^}]*)?\}").expect("code lang regex"));
    static CODE_RE: OnceLock<Regex> = OnceLock::new();
    let code_re = CODE_RE.get_or_init(|| Regex::new(r"\{code(?::[^}]*)?\}").expect("code regex"));

    let normalized = raw.replace("\r\n", "\n").replace('\r', "\n");
    let step0 = code_lang_re.replace_all(&normalized, |caps: &regex::Captures| {
        format!("```{}", &caps[1])
    });
    let step1 = code_re.replace_all(&step0, "```");
    let step2 = step1.replace("{noformat}", "```");
    step2.trim().to_string()
}

fn parse_attachments(fields: Option<&serde_json::Map<String, Value>>) -> Vec<TicketAttachment> {
    let Some(raw_attachments) = fields
        .and_then(|f| f.get("attachment"))
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };

    let mut parsed = Vec::new();
    for a in raw_attachments {
        let Some(a_obj) = a.as_object() else {
            continue;
        };
        let id = as_str(a_obj.get("id")).to_string();
        let filename = as_str(a_obj.get("filename")).to_string();
        let content_url = as_str(a_obj.get("content")).to_string();
        if id.is_empty() || filename.is_empty() || content_url.is_empty() {
            continue;
        }
        let mime_type = as_str(a_obj.get("mimeType")).to_string();
        let size = a_obj.get("size").and_then(Value::as_u64).unwrap_or(0);
        let created = as_str(a_obj.get("created")).to_string();
        let author_obj = a_obj.get("author").and_then(Value::as_object);
        let author = author_obj
            .and_then(|u| {
                u.get("displayName")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .or_else(|| u.get("name").and_then(Value::as_str).filter(|s| !s.is_empty()))
            })
            .unwrap_or("unknown")
            .to_string();

        parsed.push(TicketAttachment {
            id,
            filename,
            mime_type,
            size,
            content_url,
            author,
            created_ms: parse_iso_ms(&created),
            created,
        });
    }

    parsed.sort_by_key(|a| a.created_ms);
    parsed
}

struct SearchHit {
    key: String,
    summary: String,
    status: String,
    issue_type: String,
    priority: String,
    assignee: String,
    fix_versions: Vec<String>,
    affected_versions: Vec<String>,
    created_at: String,
    updated_at: String,
    is_assigned: bool,
    is_watched: bool,
}

fn jira_fetch_json(url: &str, token: &str) -> Result<serde_json::Map<String, Value>, String> {
    let auth_header = format!("Bearer {token}");
    let val = get_json(
        url,
        &[
            ("Accept", "application/json"),
            ("Authorization", &auth_header),
            ("User-Agent", "Mozilla/5.0"),
        ],
        12,
        false,
        "Jira",
    )?;
    val.as_object()
        .cloned()
        .ok_or_else(|| "Jira returned non-object JSON".to_string())
}

fn run_jql_search(
    jira_url: &str,
    token: &str,
    jql: &str,
) -> Result<Vec<serde_json::Map<String, Value>>, String> {
    let mut all_issues = Vec::new();
    let mut start_at: usize = 0;

    loop {
        let mut url = Url::parse(&format!("{jira_url}/rest/api/2/search"))
            .map_err(|e| format!("Invalid Jira URL: {e}"))?;
        url.query_pairs_mut()
            .append_pair("jql", jql)
            .append_pair(
                "fields",
                "summary,status,issuetype,priority,assignee,fixVersions,versions,created,updated",
            )
            .append_pair("startAt", &start_at.to_string())
            .append_pair("maxResults", "100");

        let data = jira_fetch_json(url.as_str(), token)?;
        let issues = data
            .get("issues")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or(&[]);

        for issue in issues {
            if let Some(obj) = issue.as_object() {
                all_issues.push(obj.clone());
            }
        }

        let total = data.get("total").and_then(Value::as_u64).unwrap_or(0) as usize;
        if issues.is_empty() || all_issues.len() >= total {
            break;
        }
        start_at += issues.len();
    }

    Ok(all_issues)
}

fn parse_version_names(fields: Option<&serde_json::Map<String, Value>>, key: &str) -> Vec<String> {
    let mut versions = Vec::new();
    if let Some(arr) = fields.and_then(|f| f.get(key)).and_then(Value::as_array) {
        for v in arr {
            let name = field_name(Some(v));
            if !name.is_empty() {
                versions.push(name);
            }
        }
    }
    versions
}

fn parse_search_hit(
    issue: &serde_json::Map<String, Value>,
    is_assigned: bool,
    is_watched: bool,
) -> Option<SearchHit> {
    let key = as_str(issue.get("key")).to_uppercase();
    if key.is_empty() {
        return None;
    }
    let fields = issue.get("fields").and_then(Value::as_object);

    let fix_versions = parse_version_names(fields, "fixVersions");
    let affected_versions = parse_version_names(fields, "versions");

    let status_raw = field_name(fields.and_then(|f| f.get("status")));
    let assignee_raw = field_name(fields.and_then(|f| f.get("assignee")));

    Some(SearchHit {
        key,
        summary: as_str(fields.and_then(|f| f.get("summary"))).to_string(),
        status: if status_raw.is_empty() {
            "Unknown".to_string()
        } else {
            status_raw
        },
        issue_type: field_name(fields.and_then(|f| f.get("issuetype"))),
        priority: field_name(fields.and_then(|f| f.get("priority"))),
        assignee: if assignee_raw.is_empty() {
            "Unassigned".to_string()
        } else {
            assignee_raw
        },
        fix_versions,
        affected_versions,
        created_at: as_str(fields.and_then(|f| f.get("created"))).to_string(),
        updated_at: as_str(fields.and_then(|f| f.get("updated"))).to_string(),
        is_assigned,
        is_watched,
    })
}

fn parse_comments(fields: Option<&serde_json::Map<String, Value>>) -> Vec<TicketComment> {
    let Some(raw_comments) = fields
        .and_then(|f| f.get("comment"))
        .and_then(Value::as_object)
        .and_then(|w| w.get("comments"))
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };

    let mut parsed = Vec::new();
    for c in raw_comments {
        let Some(c_obj) = c.as_object() else {
            continue;
        };
        let id = as_str(c_obj.get("id")).to_string();
        if id.is_empty() {
            continue;
        }
        let created = as_str(c_obj.get("created")).to_string();
        let body = as_str(c_obj.get("body"));

        let author_obj = c_obj.get("author").and_then(Value::as_object);
        let author = author_obj
            .and_then(|a| {
                a.get("name")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .or_else(|| a.get("key").and_then(Value::as_str).filter(|s| !s.is_empty()))
                    .or_else(|| a.get("displayName").and_then(Value::as_str).filter(|s| !s.is_empty()))
            })
            .unwrap_or("unknown")
            .to_string();
        let author_display_name = author_obj
            .and_then(|a| a.get("displayName").and_then(Value::as_str))
            .filter(|s| !s.is_empty())
            .unwrap_or(&author)
            .to_string();

        parsed.push(TicketComment {
            id,
            author,
            author_display_name,
            created_ms: parse_iso_ms(&created),
            created,
            body: clean_jira_text(body),
        });
    }

    parsed.sort_by_key(|c| c.created_ms);
    if parsed.len() > 25 {
        parsed.drain(0..(parsed.len() - 25));
    }
    parsed
}

fn parse_status_changelog(payload: &serde_json::Map<String, Value>) -> Vec<StatusChange> {
    let Some(histories) = payload
        .get("changelog")
        .and_then(Value::as_object)
        .and_then(|c| c.get("histories"))
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };

    let mut changes = Vec::new();
    for h in histories {
        let Some(h_obj) = h.as_object() else {
            continue;
        };
        let Some(items) = h_obj.get("items").and_then(Value::as_array) else {
            continue;
        };
        let id = as_str(h_obj.get("id"));
        let created = as_str(h_obj.get("created")).to_string();
        let author_obj = h_obj.get("author").and_then(Value::as_object);
        let author = author_obj
            .and_then(|a| {
                a.get("displayName")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .or_else(|| a.get("name").and_then(Value::as_str).filter(|s| !s.is_empty()))
            })
            .unwrap_or("unknown")
            .to_string();

        for item in items {
            let Some(item_obj) = item.as_object() else {
                continue;
            };
            if as_str(item_obj.get("field")).to_lowercase() != "status" {
                continue;
            }
            let from_status = item_obj
                .get("fromString")
                .and_then(Value::as_str)
                .unwrap_or("?")
                .to_string();
            let to_status = item_obj
                .get("toString")
                .and_then(Value::as_str)
                .unwrap_or("?")
                .to_string();
            changes.push(StatusChange {
                id: format!("{id}:{}", changes.len()),
                author: author.clone(),
                created_ms: parse_iso_ms(&created),
                created: created.clone(),
                from_status,
                to_status,
            });
        }
    }

    changes.sort_by_key(|c| c.created_ms);
    if changes.len() > 15 {
        changes.drain(0..(changes.len() - 15));
    }
    changes
}

pub fn collect_jira_tickets(
    config: &HubConfig,
    existing_by_key: &HashMap<String, Ticket>,
    extra_keys: &HashSet<String>,
) -> Result<Vec<Ticket>, String> {
    let token = read_secret_token(&TokenLookup {
        env_var: "ZBX_JIRA_TOKEN",
        service: &config.jira_keychain_service,
        account: &config.jira_user,
    })?;

    let assigned_jql = "project IN (ZBX, ZBXNEXT) AND assignee = currentUser() AND (statusCategory != Done OR updated >= -14d) ORDER BY updated DESC";
    let watched_jql = "project IN (ZBX, ZBXNEXT) AND watcher = currentUser() AND statusCategory != Done AND updated >= -60d ORDER BY updated DESC";

    let (assigned_res, watched_res) = thread::scope(|scope| {
        let h1 = scope.spawn(|| run_jql_search(&config.jira_url, &token, assigned_jql));
        let h2 = scope.spawn(|| run_jql_search(&config.jira_url, &token, watched_jql));
        (
            h1.join().unwrap_or_else(|_| Err("Jira assigned search panicked".to_string())),
            h2.join().unwrap_or_else(|_| Err("Jira watched search panicked".to_string())),
        )
    });

    let assigned_raw = assigned_res?;
    let watched_raw = watched_res?;

    let mut hit_by_key: HashMap<String, SearchHit> = HashMap::new();

    for raw in &assigned_raw {
        if let Some(hit) = parse_search_hit(raw, true, false) {
            hit_by_key.insert(hit.key.clone(), hit);
        }
    }

    for raw in &watched_raw {
        let Some(hit) = parse_search_hit(raw, false, true) else {
            continue;
        };
        if let Some(prev) = hit_by_key.get_mut(&hit.key) {
            prev.is_watched = true;
        } else {
            hit_by_key.insert(hit.key.clone(), hit);
        }
    }

    let missing_extra: Vec<String> = extra_keys
        .iter()
        .filter(|k| !hit_by_key.contains_key(*k))
        .cloned()
        .collect();

    for batch in missing_extra.chunks(50) {
        let jql = format!("key IN ({})", batch.join(","));
        if let Ok(batch_raw) = run_jql_search(&config.jira_url, &token, &jql) {
            for raw in &batch_raw {
                if let Some(hit) = parse_search_hit(raw, false, false) {
                    hit_by_key.entry(hit.key.clone()).or_insert(hit);
                }
            }
        }
    }

    let now = now_ms();
    let hits: Vec<SearchHit> = hit_by_key.into_values().collect();

    let tickets = map_limited(&hits, 5, |hit| {
        if let Some(existing) = existing_by_key.get(&hit.key) {
            if existing.details_updated_at.as_deref() == Some(hit.updated_at.as_str()) {
                return Ticket {
                    summary: hit.summary.clone(),
                    status: hit.status.clone(),
                    issue_type: hit.issue_type.clone(),
                    priority: hit.priority.clone(),
                    assignee: hit.assignee.clone(),
                    fix_versions: hit.fix_versions.clone(),
                    affected_versions: hit.affected_versions.clone(),
                    is_assigned: hit.is_assigned,
                    is_watched: hit.is_watched,
                    created_at: hit.created_at.clone(),
                    updated_at: hit.updated_at.clone(),
                    synced_at: now,
                    ..existing.clone()
                };
            }
        }

        let detail_url = format!(
            "{}/rest/api/2/issue/{}?expand=changelog&fields=comment,description,attachment",
            config.jira_url,
            urlencoding::encode(&hit.key)
        );

        match jira_fetch_json(&detail_url, &token) {
            Ok(detail) => {
                let fields = detail.get("fields").and_then(Value::as_object);
                let description = clean_jira_text(
                    as_str(fields.and_then(|f| f.get("description"))),
                );
                let comments = parse_comments(fields);
                let changelog = parse_status_changelog(&detail);
                let attachments = parse_attachments(fields);

                Ticket {
                    key: hit.key.clone(),
                    summary: hit.summary.clone(),
                    status: hit.status.clone(),
                    issue_type: hit.issue_type.clone(),
                    priority: hit.priority.clone(),
                    assignee: hit.assignee.clone(),
                    fix_versions: hit.fix_versions.clone(),
                    affected_versions: hit.affected_versions.clone(),
                    is_assigned: hit.is_assigned,
                    is_watched: hit.is_watched,
                    created_at: hit.created_at.clone(),
                    updated_at: hit.updated_at.clone(),
                    details_updated_at: Some(hit.updated_at.clone()),
                    description,
                    comments,
                    changelog,
                    attachments,
                    synced_at: now,
                }
            }
            Err(_) => {
                let existing = existing_by_key.get(&hit.key);
                Ticket {
                    key: hit.key.clone(),
                    summary: hit.summary.clone(),
                    status: hit.status.clone(),
                    issue_type: hit.issue_type.clone(),
                    priority: hit.priority.clone(),
                    assignee: hit.assignee.clone(),
                    fix_versions: hit.fix_versions.clone(),
                    affected_versions: hit.affected_versions.clone(),
                    is_assigned: hit.is_assigned,
                    is_watched: hit.is_watched,
                    created_at: hit.created_at.clone(),
                    updated_at: hit.updated_at.clone(),
                    details_updated_at: existing.and_then(|e| e.details_updated_at.clone()),
                    description: existing.map(|e| e.description.clone()).unwrap_or_default(),
                    comments: existing.map(|e| e.comments.clone()).unwrap_or_default(),
                    changelog: existing.map(|e| e.changelog.clone()).unwrap_or_default(),
                    attachments: existing.map(|e| e.attachments.clone()).unwrap_or_default(),
                    synced_at: now,
                }
            }
        }
    });

    Ok(tickets)
}
