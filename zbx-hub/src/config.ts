import os from "node:os";
import path from "node:path";
import type { AdapterMode, JenkinsJobName } from "./types.ts";

export interface HubConfig {
  readonly hubDir: string;
  readonly stateDir: string;
  readonly dbPath: string;
  readonly snapshotPath: string;
  readonly agentsDir: string;
  readonly jiraUrl: string;
  readonly jiraUser: string;
  readonly jiraKeychainService: string;
  readonly bitbucketUrl: string;
  readonly bitbucketProject: string;
  readonly bitbucketRepo: string;
  readonly bitbucketUser: string;
  readonly bitbucketKeychainService: string;
  readonly jenkinsUrl: string;
  readonly jenkinsUser: string;
  readonly jenkinsKeychainService: string;
  readonly jenkinsJobs: readonly JenkinsJobName[];
  readonly insecureTls: boolean;
  readonly repoCandidates: readonly string[];
  readonly adapter: AdapterMode;
  readonly syncIntervalMs: number;
  readonly originalCwd: string;
}

function trimTrailingSlash(url: string): string {
  return url.replace(/\/+$/, "");
}

function expandHome(rawPath: string): string {
  if (rawPath === "~") return os.homedir();
  if (rawPath.startsWith("~/")) {
    return path.join(os.homedir(), rawPath.slice(2));
  }
  return rawPath;
}

export function loadConfig(env: Record<string, string | undefined> = process.env): HubConfig {
  const home = os.homedir();
  const xdgState = env.XDG_STATE_HOME?.trim() || path.join(home, ".local", "state");
  const stateDir = path.join(xdgState, "zbx-hub");
  const hubDir = path.resolve(import.meta.dir, "..");

  const jiraUser = env.ZBX_JIRA_USER?.trim() || "ggrigorjevs";
  const insecureTlsEnv = env.ZBX_HUB_INSECURE_TLS ?? env.ZBX_PR_INSECURE_TLS;
  const insecureTls = insecureTlsEnv !== "0";

  const syncIntervalParsed = Number(env.ZBX_HUB_SYNC_INTERVAL_MS);
  const syncIntervalMs =
    Number.isFinite(syncIntervalParsed) && syncIntervalParsed >= 5_000
      ? syncIntervalParsed
      : 60_000;

  const repoCandidates: string[] = [];
  if (env.ZBX_WORKTREE_REPO?.trim()) {
    repoCandidates.push(expandHome(env.ZBX_WORKTREE_REPO.trim()));
  }
  repoCandidates.push(
    path.join(home, "work", "zbx", "branches", "zabbix"),
    path.join(home, "work", "zbx", "branches", "master"),
  );

  return {
    hubDir,
    stateDir,
    dbPath: path.join(stateDir, "hub.db"),
    snapshotPath: path.join(stateDir, "snapshot.json"),
    agentsDir: path.join(stateDir, "agents"),
    jiraUrl: trimTrailingSlash(env.ZBX_JIRA_URL?.trim() || "https://support.zabbix.com"),
    jiraUser,
    jiraKeychainService:
      env.ZBX_JIRA_KEYCHAIN_SERVICE?.trim() || "jira-support.zabbix.com",
    bitbucketUrl: trimTrailingSlash(env.ZBX_BITBUCKET_URL?.trim() || "https://git.zabbix.com"),
    bitbucketProject: env.ZBX_BITBUCKET_PROJECT?.trim() || "ZBX",
    bitbucketRepo: env.ZBX_BITBUCKET_REPOSITORY?.trim() || "zabbix",
    bitbucketUser: env.ZBX_BITBUCKET_USER?.trim() || jiraUser,
    bitbucketKeychainService:
      env.ZBX_BITBUCKET_KEYCHAIN_SERVICE?.trim() || "git.zabbix.com",
    jenkinsUrl: trimTrailingSlash(env.ZBX_JENKINS_URL?.trim() || "https://ci.zabbix.lan"),
    jenkinsUser: env.ZBX_JENKINS_USER?.trim() || jiraUser,
    jenkinsKeychainService:
      env.ZBX_JENKINS_KEYCHAIN_SERVICE?.trim() || "jenkins-ci.zabbix.lan",
    jenkinsJobs: ["api", "frontend", "frontend-phpunit", "syntax-check"],
    insecureTls,
    repoCandidates,
    adapter: env.ZBX_HUB_ADAPTER?.trim() || "auto",
    syncIntervalMs,
    originalCwd: env.ZBX_HUB_ORIG_CWD?.trim() || process.cwd(),
  };
}
