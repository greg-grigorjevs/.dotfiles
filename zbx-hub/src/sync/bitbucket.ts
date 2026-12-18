import type { HubConfig } from "../config.ts";
import { readSecretToken } from "../keychain.ts";
import { extractTicketKey } from "../ticket-key.ts";
import type { PullRequestInfo, ReviewStatus } from "../types.ts";

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function asString(value: unknown, fallback = ""): string {
  return typeof value === "string" ? value : fallback;
}

function asNumber(value: unknown, fallback = 0): number {
  return typeof value === "number" && Number.isFinite(value) ? value : fallback;
}

function parseReviewStatus(raw: unknown): ReviewStatus {
  if (raw === "APPROVED") return "APPROVED";
  if (raw === "NEEDS_WORK") return "NEEDS_WORK";
  return "UNAPPROVED";
}

function extractUsername(userObj: unknown): string {
  if (!isRecord(userObj)) return "";
  return asString(userObj.slug) || asString(userObj.name) || asString(userObj.displayName);
}

function extractPrUrl(
  raw: Record<string, unknown>,
  config: HubConfig,
  id: number,
): string {
  if (isRecord(raw.links) && Array.isArray(raw.links.self)) {
    const first = raw.links.self[0];
    if (isRecord(first) && typeof first.href === "string" && first.href) {
      return first.href;
    }
  }
  return `${config.bitbucketUrl}/projects/${encodeURIComponent(config.bitbucketProject)}/repos/${encodeURIComponent(config.bitbucketRepo)}/pull-requests/${id}`;
}

export async function collectBitbucketPrs(
  config: HubConfig,
  trackedTicketKeys: ReadonlySet<string>,
): Promise<PullRequestInfo[]> {
  const token = await readSecretToken({
    envVar: "ZBX_BITBUCKET_TOKEN",
    service: config.bitbucketKeychainService,
    account: config.bitbucketUser,
  });

  const userLower = config.bitbucketUser.toLowerCase();
  const baseUrl = `${config.bitbucketUrl}/rest/api/1.0/projects/${encodeURIComponent(config.bitbucketProject)}/repos/${encodeURIComponent(config.bitbucketRepo)}/pull-requests`;

  const collected: PullRequestInfo[] = [];
  let start = 0;

  while (true) {
    const url = `${baseUrl}?state=OPEN&limit=1000&start=${start}`;
    const response = await fetch(url, {
      headers: {
        Accept: "application/json",
        Authorization: `Bearer ${token}`,
      },
      tls: {
        rejectUnauthorized: !config.insecureTls,
      },
      signal: AbortSignal.timeout(10_000),
    });

    if (!response.ok) {
      throw new Error(`Bitbucket HTTP ${response.status}`);
    }

    const payload: unknown = await response.json();
    if (!isRecord(payload) || !Array.isArray(payload.values)) {
      throw new Error("Bitbucket returned unexpected JSON payload");
    }

    for (const raw of payload.values) {
      if (!isRecord(raw)) continue;

      const id = asNumber(raw.id, -1);
      if (id < 0) continue;

      const title = asString(raw.title);
      const fromRef = isRecord(raw.fromRef) ? raw.fromRef : {};
      const toRef = isRecord(raw.toRef) ? raw.toRef : {};
      const fromBranch = asString(fromRef.displayId);
      const toBranch = asString(toRef.displayId);

      const authorObj = isRecord(raw.author) ? raw.author.user : undefined;
      const author = extractUsername(authorObj);
      const isAuthor = author.toLowerCase() === userLower;

      let isReviewer = false;
      let myReviewStatus: ReviewStatus | null = null;
      let approvals = 0;
      let needsWork = 0;

      if (Array.isArray(raw.reviewers)) {
        for (const rev of raw.reviewers) {
          if (!isRecord(rev)) continue;
          const status = parseReviewStatus(rev.status);
          if (status === "APPROVED" || rev.approved === true) approvals++;
          if (status === "NEEDS_WORK") needsWork++;

          const revUser = extractUsername(rev.user);
          if (revUser.toLowerCase() === userLower) {
            isReviewer = true;
            myReviewStatus = rev.approved === true ? "APPROVED" : status;
          }
        }
      }

      const ticketKey =
        extractTicketKey(fromBranch) ?? extractTicketKey(title);

      const isTrackedLocal =
        ticketKey !== null && trackedTicketKeys.has(ticketKey);

      if (!isAuthor && !isReviewer && !isTrackedLocal) {
        continue;
      }

      const properties = isRecord(raw.properties) ? raw.properties : {};
      collected.push({
        id,
        title,
        url: extractPrUrl(raw, config, id),
        ticketKey,
        fromBranch,
        toBranch,
        author,
        isAuthor,
        isReviewer,
        myReviewStatus,
        approvals,
        needsWork,
        commentCount: asNumber(properties.commentCount, 0),
        openTaskCount: asNumber(properties.openTaskCount, 0),
        updatedDate: asNumber(raw.updatedDate, 0),
      });
    }

    const isLastPage = payload.isLastPage === true;
    const nextPageStart = asNumber(payload.nextPageStart, -1);
    if (isLastPage || nextPageStart <= start) {
      break;
    }
    start = nextPageStart;
  }

  return collected;
}
