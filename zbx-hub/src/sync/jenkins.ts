import type { HubConfig } from "../config.ts";
import { readSecretToken } from "../keychain.ts";
import { extractTicketKey, normalizeBranchName } from "../ticket-key.ts";
import type { BuildResult, JenkinsBuildInfo, JenkinsJobName } from "../types.ts";

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function asString(value: unknown, fallback = ""): string {
  return typeof value === "string" ? value : fallback;
}

function asNumber(value: unknown, fallback = 0): number {
  return typeof value === "number" && Number.isFinite(value) ? value : fallback;
}

function parseBuildResult(raw: unknown, building: boolean): BuildResult {
  if (building) return "BUILDING";
  if (raw === "SUCCESS") return "SUCCESS";
  if (raw === "FAILURE") return "FAILURE";
  if (raw === "UNSTABLE") return "UNSTABLE";
  if (raw === "ABORTED") return "ABORTED";
  return "UNKNOWN";
}

function extractBranchParam(build: Record<string, unknown>): string | null {
  if (!Array.isArray(build.actions)) return null;
  for (const action of build.actions) {
    if (!isRecord(action) || !Array.isArray(action.parameters)) continue;
    for (const param of action.parameters) {
      if (!isRecord(param)) continue;
      if (asString(param.name) === "BRANCH") {
        const val = asString(param.value).trim();
        if (val) return val;
      }
    }
  }
  return null;
}

export async function collectJenkinsBuilds(
  config: HubConfig,
  trackedBranches: ReadonlySet<string>,
): Promise<JenkinsBuildInfo[]> {
  if (trackedBranches.size === 0) return [];

  const token = await readSecretToken({
    envVar: "ZBX_JENKINS_TOKEN",
    service: config.jenkinsKeychainService,
    account: config.jenkinsUser,
  });

  const authHeader = `Basic ${Buffer.from(`${config.jenkinsUser}:${token}`).toString("base64")}`;
  const normalizedTracked = new Set<string>();
  for (const branch of trackedBranches) {
    normalizedTracked.add(normalizeBranchName(branch));
  }

  const fetchJob = async (job: JenkinsJobName): Promise<JenkinsBuildInfo[]> => {
    const url = `${config.jenkinsUrl}/job/zabbix-dev/job/${encodeURIComponent(job)}/api/json?tree=builds[number,building,result,timestamp,actions[parameters[name,value]]]{0,50}`;
    const response = await fetch(url, {
      headers: {
        Accept: "application/json",
        Authorization: authHeader,
      },
      tls: {
        rejectUnauthorized: !config.insecureTls,
      },
      signal: AbortSignal.timeout(6_000),
    });

    if (!response.ok) {
      throw new Error(`Jenkins ${job} HTTP ${response.status}`);
    }

    const payload: unknown = await response.json();
    if (!isRecord(payload) || !Array.isArray(payload.builds)) {
      return [];
    }

    const latestByBranch = new Map<string, JenkinsBuildInfo>();

    for (const rawBuild of payload.builds) {
      if (!isRecord(rawBuild)) continue;
      const branchParam = extractBranchParam(rawBuild);
      if (!branchParam) continue;

      const normalized = normalizeBranchName(branchParam);
      if (!normalizedTracked.has(normalized)) continue;

      const buildNumber = asNumber(rawBuild.number, 0);
      if (buildNumber <= 0) continue;

      const prev = latestByBranch.get(normalized);
      if (prev && prev.buildNumber >= buildNumber) continue;

      const building = rawBuild.building === true;
      latestByBranch.set(normalized, {
        branch: normalized,
        ticketKey: extractTicketKey(normalized),
        job,
        buildNumber,
        building,
        result: parseBuildResult(rawBuild.result, building),
        timestamp: asNumber(rawBuild.timestamp, 0),
        url: `${config.jenkinsUrl}/job/zabbix-dev/job/${encodeURIComponent(job)}/${buildNumber}/`,
      });
    }

    return Array.from(latestByBranch.values());
  };

  const perJob = await Promise.all(config.jenkinsJobs.map(fetchJob));
  return perJob.flat();
}
