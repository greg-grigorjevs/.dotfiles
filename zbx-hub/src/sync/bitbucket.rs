use std::collections::HashSet;

use serde_json::Value;

use crate::config::HubConfig;
use crate::http::get_json;
use crate::keychain::{read_secret_token, TokenLookup};
use crate::ticket_key::extract_ticket_key;
use crate::types::{PullRequestInfo, ReviewStatus};

fn parse_review_status(raw: Option<&str>) -> ReviewStatus {
    match raw {
        Some("APPROVED") => ReviewStatus::Approved,
        Some("NEEDS_WORK") => ReviewStatus::NeedsWork,
        _ => ReviewStatus::Unapproved,
    }
}

fn extract_username(user_obj: Option<&Value>) -> String {
    let Some(obj) = user_obj.and_then(Value::as_object) else {
        return String::new();
    };
    obj.get("slug")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .or_else(|| obj.get("name").and_then(Value::as_str).filter(|s| !s.is_empty()))
        .or_else(|| obj.get("displayName").and_then(Value::as_str))
        .unwrap_or("")
        .to_string()
}

fn extract_pr_url(raw: &serde_json::Map<String, Value>, config: &HubConfig, id: i64) -> String {
    if let Some(href) = raw
        .get("links")
        .and_then(Value::as_object)
        .and_then(|l| l.get("self"))
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .and_then(Value::as_object)
        .and_then(|first| first.get("href"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
    {
        return href.to_string();
    }

    format!(
        "{}/projects/{}/repos/{}/pull-requests/{}",
        config.bitbucket_url,
        urlencoding::encode(&config.bitbucket_project),
        urlencoding::encode(&config.bitbucket_repo),
        id
    )
}

pub fn collect_bitbucket_prs(
    config: &HubConfig,
    tracked_ticket_keys: &HashSet<String>,
) -> Result<Vec<PullRequestInfo>, String> {
    let token = read_secret_token(&TokenLookup {
        env_var: "ZBX_BITBUCKET_TOKEN",
        service: &config.bitbucket_keychain_service,
        account: &config.bitbucket_user,
    })?;

    let user_lower = config.bitbucket_user.to_lowercase();
    let base_url = format!(
        "{}/rest/api/1.0/projects/{}/repos/{}/pull-requests",
        config.bitbucket_url,
        urlencoding::encode(&config.bitbucket_project),
        urlencoding::encode(&config.bitbucket_repo)
    );
    let auth_header = format!("Bearer {token}");

    let mut collected = Vec::new();
    let mut start: i64 = 0;

    loop {
        let url = format!("{base_url}?state=OPEN&limit=1000&start={start}");
        let payload = get_json(
            &url,
            &[
                ("Accept", "application/json"),
                ("Authorization", &auth_header),
            ],
            10,
            config.insecure_tls,
            "Bitbucket",
        )?;

        let Some(obj) = payload.as_object() else {
            return Err("Bitbucket returned unexpected JSON payload".to_string());
        };
        let Some(values) = obj.get("values").and_then(Value::as_array) else {
            return Err("Bitbucket returned unexpected JSON payload".to_string());
        };

        for raw in values {
            let Some(pr_obj) = raw.as_object() else {
                continue;
            };
            let id = pr_obj.get("id").and_then(Value::as_i64).unwrap_or(-1);
            if id < 0 {
                continue;
            }

            let title = pr_obj
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();

            let from_branch = pr_obj
                .get("fromRef")
                .and_then(Value::as_object)
                .and_then(|r| r.get("displayId"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let to_branch = pr_obj
                .get("toRef")
                .and_then(Value::as_object)
                .and_then(|r| r.get("displayId"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();

            let author_user = pr_obj
                .get("author")
                .and_then(Value::as_object)
                .and_then(|a| a.get("user"));
            let author = extract_username(author_user);
            let is_author = author.to_lowercase() == user_lower;

            let mut is_reviewer = false;
            let mut my_review_status: Option<ReviewStatus> = None;
            let mut approvals = 0usize;
            let mut needs_work = 0usize;

            if let Some(reviewers) = pr_obj.get("reviewers").and_then(Value::as_array) {
                for rev in reviewers {
                    let Some(rev_obj) = rev.as_object() else {
                        continue;
                    };
                    let status = parse_review_status(rev_obj.get("status").and_then(Value::as_str));
                    let approved = rev_obj.get("approved").and_then(Value::as_bool) == Some(true);
                    if status == ReviewStatus::Approved || approved {
                        approvals += 1;
                    }
                    if status == ReviewStatus::NeedsWork {
                        needs_work += 1;
                    }

                    let rev_user = extract_username(rev_obj.get("user"));
                    if rev_user.to_lowercase() == user_lower {
                        is_reviewer = true;
                        my_review_status = Some(if approved {
                            ReviewStatus::Approved
                        } else {
                            status
                        });
                    }
                }
            }

            let ticket_key = extract_ticket_key(Some(&from_branch))
                .or_else(|| extract_ticket_key(Some(&title)));
            let is_tracked_local = ticket_key
                .as_ref()
                .is_some_and(|tk| tracked_ticket_keys.contains(tk));

            if !is_author && !is_reviewer && !is_tracked_local {
                continue;
            }

            let properties = pr_obj.get("properties").and_then(Value::as_object);
            let comment_count = properties
                .and_then(|p| p.get("commentCount"))
                .and_then(Value::as_u64)
                .unwrap_or(0) as usize;
            let open_task_count = properties
                .and_then(|p| p.get("openTaskCount"))
                .and_then(Value::as_u64)
                .unwrap_or(0) as usize;
            let updated_date = pr_obj
                .get("updatedDate")
                .and_then(Value::as_i64)
                .unwrap_or(0);

            collected.push(PullRequestInfo {
                id,
                title,
                url: extract_pr_url(pr_obj, config, id),
                ticket_key,
                from_branch,
                to_branch,
                author,
                is_author,
                is_reviewer,
                my_review_status,
                approvals,
                needs_work,
                comment_count,
                open_task_count,
                updated_date,
            });
        }

        let is_last_page = obj.get("isLastPage").and_then(Value::as_bool) == Some(true);
        let next_page_start = obj
            .get("nextPageStart")
            .and_then(Value::as_i64)
            .unwrap_or(-1);
        if is_last_page || next_page_start <= start {
            break;
        }
        start = next_page_start;
    }

    Ok(collected)
}
