use std::collections::{HashMap, HashSet};
use std::thread;

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use serde_json::Value;

use crate::config::HubConfig;
use crate::http::get_json;
use crate::keychain::{read_secret_token, TokenLookup};
use crate::ticket_key::{extract_ticket_key, normalize_branch_name};
use crate::types::{BuildResult, JenkinsBuildInfo, JenkinsJobName};

fn parse_build_result(raw: Option<&str>, building: bool) -> BuildResult {
    if building {
        return BuildResult::Building;
    }
    match raw {
        Some("SUCCESS") => BuildResult::Success,
        Some("FAILURE") => BuildResult::Failure,
        Some("UNSTABLE") => BuildResult::Unstable,
        Some("ABORTED") => BuildResult::Aborted,
        _ => BuildResult::Unknown,
    }
}

fn extract_branch_param(build: &serde_json::Map<String, Value>) -> Option<String> {
    let actions = build.get("actions")?.as_array()?;
    for action in actions {
        let Some(params) = action.get("parameters").and_then(Value::as_array) else {
            continue;
        };
        for param in params {
            let Some(p_obj) = param.as_object() else {
                continue;
            };
            if p_obj.get("name").and_then(Value::as_str) == Some("BRANCH") {
                if let Some(val) = p_obj.get("value").and_then(Value::as_str) {
                    let trimmed = val.trim();
                    if !trimmed.is_empty() {
                        return Some(trimmed.to_string());
                    }
                }
            }
        }
    }
    None
}

fn fetch_job(
    config: &HubConfig,
    auth_header: &str,
    normalized_tracked: &HashSet<String>,
    job: JenkinsJobName,
) -> Result<Vec<JenkinsBuildInfo>, String> {
    let job_name = job.as_str();
    let url = format!(
        "{}/job/zabbix-dev/job/{}/api/json?tree=builds[number,building,result,timestamp,actions[parameters[name,value]]]{{0,50}}",
        config.jenkins_url,
        urlencoding::encode(job_name)
    );

    let payload = get_json(
        &url,
        &[
            ("Accept", "application/json"),
            ("Authorization", auth_header),
        ],
        6,
        config.insecure_tls,
        &format!("Jenkins {job_name}"),
    )?;

    let Some(builds) = payload.get("builds").and_then(Value::as_array) else {
        return Ok(Vec::new());
    };

    let mut latest_by_branch: HashMap<String, JenkinsBuildInfo> = HashMap::new();

    for raw_build in builds {
        let Some(build_obj) = raw_build.as_object() else {
            continue;
        };
        let Some(branch_param) = extract_branch_param(build_obj) else {
            continue;
        };
        let normalized = normalize_branch_name(&branch_param);
        if !normalized_tracked.contains(&normalized) {
            continue;
        }

        let build_number = build_obj
            .get("number")
            .and_then(Value::as_i64)
            .unwrap_or(0);
        if build_number <= 0 {
            continue;
        }

        if let Some(prev) = latest_by_branch.get(&normalized) {
            if prev.build_number >= build_number {
                continue;
            }
        }

        let building = build_obj.get("building").and_then(Value::as_bool) == Some(true);
        let result = parse_build_result(build_obj.get("result").and_then(Value::as_str), building);
        let timestamp = build_obj
            .get("timestamp")
            .and_then(Value::as_i64)
            .unwrap_or(0);

        latest_by_branch.insert(
            normalized.clone(),
            JenkinsBuildInfo {
                ticket_key: extract_ticket_key(Some(&normalized)),
                branch: normalized,
                job,
                build_number,
                building,
                result,
                timestamp,
                url: format!(
                    "{}/job/zabbix-dev/job/{}/{}/",
                    config.jenkins_url,
                    urlencoding::encode(job_name),
                    build_number
                ),
            },
        );
    }

    Ok(latest_by_branch.into_values().collect())
}

pub fn collect_jenkins_builds(
    config: &HubConfig,
    tracked_branches: &HashSet<String>,
) -> Result<Vec<JenkinsBuildInfo>, String> {
    if tracked_branches.is_empty() {
        return Ok(Vec::new());
    }

    let token = read_secret_token(&TokenLookup {
        env_var: "ZBX_JENKINS_TOKEN",
        service: &config.jenkins_keychain_service,
        account: &config.jenkins_user,
    })?;

    let creds = format!("{}:{token}", config.jenkins_user);
    let auth_header = format!("Basic {}", BASE64.encode(creds.as_bytes()));

    let normalized_tracked: HashSet<String> = tracked_branches
        .iter()
        .map(|b| normalize_branch_name(b))
        .collect();

    let results: Vec<Result<Vec<JenkinsBuildInfo>, String>> = thread::scope(|scope| {
        let handles: Vec<_> = config
            .jenkins_jobs
            .iter()
            .map(|&job| {
                let auth_ref = &auth_header;
                let tracked_ref = &normalized_tracked;
                scope.spawn(move || fetch_job(config, auth_ref, tracked_ref, job))
            })
            .collect();

        handles
            .into_iter()
            .map(|h| h.join().unwrap_or_else(|_| Err("Jenkins job thread panicked".to_string())))
            .collect()
    });

    let mut all = Vec::new();
    for res in results {
        all.extend(res?);
    }
    Ok(all)
}
