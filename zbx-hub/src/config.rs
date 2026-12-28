use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use crate::types::JenkinsJobName;

#[derive(Debug, Clone)]
pub struct HubConfig {
    pub hub_dir: PathBuf,
    pub db_path: PathBuf,
    pub snapshot_path: PathBuf,
    pub agents_dir: PathBuf,
    pub attachments_dir: PathBuf,
    pub obsidian_vault: PathBuf,
    pub jira_url: String,
    pub jira_user: String,
    pub jira_keychain_service: String,
    pub bitbucket_url: String,
    pub bitbucket_project: String,
    pub bitbucket_repo: String,
    pub bitbucket_user: String,
    pub bitbucket_keychain_service: String,
    pub jenkins_url: String,
    pub jenkins_user: String,
    pub jenkins_keychain_service: String,
    pub jenkins_jobs: Vec<JenkinsJobName>,
    pub insecure_tls: bool,
    pub repo_candidates: Vec<PathBuf>,
    pub adapter: String,
    pub sync_interval_ms: u64,
    pub original_cwd: PathBuf,
}

fn trim_trailing_slash(url: &str) -> String {
    url.trim_end_matches('/').to_string()
}

fn non_empty(env: &HashMap<String, String>, key: &str) -> Option<String> {
    env.get(key)
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

fn expand_home(raw: &str, home: &Path) -> PathBuf {
    if raw == "~" {
        return home.to_path_buf();
    }
    if let Some(rest) = raw.strip_prefix("~/") {
        return home.join(rest);
    }
    PathBuf::from(raw)
}

fn resolve_hub_dir(env: &HashMap<String, String>, original_cwd: &Path) -> PathBuf {
    if let Some(explicit) = non_empty(env, "ZBX_HUB_DIR") {
        return PathBuf::from(explicit);
    }
    if let Ok(exe) = env::current_exe() {
        let canonical = fs::canonicalize(&exe).unwrap_or(exe);
        for ancestor in canonical.ancestors() {
            if ancestor.join("adapters").join("plain.sh").is_file() {
                return ancestor.to_path_buf();
            }
        }
    }
    if original_cwd.join("adapters").join("plain.sh").is_file() {
        return original_cwd.to_path_buf();
    }
    original_cwd.to_path_buf()
}

pub fn load_config() -> HubConfig {
    let env_map: HashMap<String, String> = env::vars().collect();
    load_config_from_env(&env_map)
}

pub fn load_config_from_env(env: &HashMap<String, String>) -> HubConfig {
    let home = non_empty(env, "HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/tmp"));

    let xdg_state = non_empty(env, "XDG_STATE_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".local").join("state"));
    let state_dir = xdg_state.join("zbx-hub");

    let original_cwd = non_empty(env, "ZBX_HUB_ORIG_CWD")
        .map(PathBuf::from)
        .or_else(|| env::current_dir().ok())
        .unwrap_or_else(|| PathBuf::from("."));

    let hub_dir = resolve_hub_dir(env, &original_cwd);

    let jira_user = non_empty(env, "ZBX_JIRA_USER").unwrap_or_else(|| "ggrigorjevs".to_string());
    let insecure_tls_env = env
        .get("ZBX_HUB_INSECURE_TLS")
        .or_else(|| env.get("ZBX_PR_INSECURE_TLS"))
        .map(String::as_str);
    let insecure_tls = insecure_tls_env != Some("0");

    let sync_interval_ms = non_empty(env, "ZBX_HUB_SYNC_INTERVAL_MS")
        .and_then(|v| v.parse::<u64>().ok())
        .filter(|&v| v >= 5_000)
        .unwrap_or(60_000);

    let mut repo_candidates = Vec::new();
    if let Some(worktree_repo) = non_empty(env, "ZBX_WORKTREE_REPO") {
        repo_candidates.push(expand_home(&worktree_repo, &home));
    }
    repo_candidates.push(home.join("work").join("zbx").join("branches").join("zabbix"));
    repo_candidates.push(home.join("work").join("zbx").join("branches").join("master"));

    let bitbucket_user = non_empty(env, "ZBX_BITBUCKET_USER").unwrap_or_else(|| jira_user.clone());
    let jenkins_user = non_empty(env, "ZBX_JENKINS_USER").unwrap_or_else(|| jira_user.clone());

    HubConfig {
        hub_dir,
        db_path: state_dir.join("hub.db"),
        snapshot_path: state_dir.join("snapshot.json"),
        agents_dir: state_dir.join("agents"),
        attachments_dir: state_dir.join("attachments"),
        obsidian_vault: non_empty(env, "OBSIDIAN_VAULT")
            .map(|p| expand_home(&p, &home))
            .unwrap_or_else(|| {
                home.join("Library")
                    .join("Mobile Documents")
                    .join("iCloud~md~obsidian")
                    .join("Documents")
                    .join("vault")
            }),
        jira_url: trim_trailing_slash(
            &non_empty(env, "ZBX_JIRA_URL")
                .unwrap_or_else(|| "https://support.zabbix.com".to_string()),
        ),
        jira_user,
        jira_keychain_service: non_empty(env, "ZBX_JIRA_KEYCHAIN_SERVICE")
            .unwrap_or_else(|| "jira-support.zabbix.com".to_string()),
        bitbucket_url: trim_trailing_slash(
            &non_empty(env, "ZBX_BITBUCKET_URL")
                .unwrap_or_else(|| "https://git.zabbix.com".to_string()),
        ),
        bitbucket_project: non_empty(env, "ZBX_BITBUCKET_PROJECT")
            .unwrap_or_else(|| "ZBX".to_string()),
        bitbucket_repo: non_empty(env, "ZBX_BITBUCKET_REPOSITORY")
            .unwrap_or_else(|| "zabbix".to_string()),
        bitbucket_user,
        bitbucket_keychain_service: non_empty(env, "ZBX_BITBUCKET_KEYCHAIN_SERVICE")
            .unwrap_or_else(|| "git.zabbix.com".to_string()),
        jenkins_url: trim_trailing_slash(
            &non_empty(env, "ZBX_JENKINS_URL")
                .unwrap_or_else(|| "https://ci.zabbix.lan".to_string()),
        ),
        jenkins_user,
        jenkins_keychain_service: non_empty(env, "ZBX_JENKINS_KEYCHAIN_SERVICE")
            .unwrap_or_else(|| "jenkins-ci.zabbix.lan".to_string()),
        jenkins_jobs: vec![
            JenkinsJobName::Api,
            JenkinsJobName::Frontend,
            JenkinsJobName::FrontendPhpunit,
            JenkinsJobName::SyntaxCheck,
        ],
        insecure_tls,
        repo_candidates,
        adapter: non_empty(env, "ZBX_HUB_ADAPTER").unwrap_or_else(|| "auto".to_string()),
        sync_interval_ms,
        original_cwd,
    }
}
