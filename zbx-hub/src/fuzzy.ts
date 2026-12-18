import type { TaskRecord } from "./types.ts";

export interface FuzzyMatchResult {
  readonly matched: boolean;
  readonly score: number;
}

const WORD_SEPARATORS = new Set([" ", "-", "_", ".", "/", ":", "[", "("]);

export function fuzzyMatch(query: string, text: string): FuzzyMatchResult {
  const normalizedQuery = query.trim().toLowerCase();
  if (!normalizedQuery) {
    return { matched: true, score: 0 };
  }

  const normalizedText = text.toLowerCase();
  if (!normalizedText) {
    return { matched: false, score: 0 };
  }

  const exactIndex = normalizedText.indexOf(normalizedQuery);
  if (exactIndex !== -1) {
    let bonus = 120;
    if (exactIndex === 0) {
      bonus += 40;
    } else if (WORD_SEPARATORS.has(normalizedText[exactIndex - 1] ?? "")) {
      bonus += 25;
    }
    bonus -= Math.min(exactIndex, 40);
    return { matched: true, score: bonus };
  }

  let queryIndex = 0;
  let score = 0;
  let consecutive = 0;
  let firstMatchIndex = -1;

  for (let i = 0; i < normalizedText.length && queryIndex < normalizedQuery.length; i++) {
    if (normalizedText[i] === normalizedQuery[queryIndex]) {
      if (firstMatchIndex === -1) firstMatchIndex = i;
      score += 10 + consecutive * 6;
      if (i === 0 || WORD_SEPARATORS.has(normalizedText[i - 1] ?? "")) {
        score += 12;
      }
      consecutive++;
      queryIndex++;
    } else {
      consecutive = 0;
      if (queryIndex > 0) {
        score -= 1;
      }
    }
  }

  if (queryIndex < normalizedQuery.length) {
    return { matched: false, score: 0 };
  }

  if (firstMatchIndex > 0) {
    score -= Math.min(firstMatchIndex, 20);
  }

  return { matched: true, score };
}

export function scoreTask(query: string, task: TaskRecord): number | null {
  const trimmed = query.trim();
  if (!trimmed) return 0;

  const terms = trimmed.split(/\s+/).filter(Boolean);
  const fields: ReadonlyArray<readonly [string, number]> = [
    [task.key, 50],
    [task.summary, 25],
    [task.status, 15],
    [task.relations.join(" "), 12],
    [task.worktrees.map((wt) => `${wt.branch} ${wt.version ?? ""}`).join(" "), 18],
    [task.pullRequests.map((pr) => `#${pr.id} ${pr.title} ${pr.author}`).join(" "), 15],
    [task.agents.map((a) => `${a.agent} ${a.state} ${a.summary}`).join(" "), 14],
    [task.sessions.map((s) => s.name).join(" "), 12],
  ];

  let totalScore = 0;
  for (const term of terms) {
    let bestTermScore: number | null = null;
    for (const [text, weight] of fields) {
      if (!text) continue;
      const res = fuzzyMatch(term, text);
      if (res.matched) {
        const weighted = res.score + weight;
        if (bestTermScore === null || weighted > bestTermScore) {
          bestTermScore = weighted;
        }
      }
    }
    if (bestTermScore === null) {
      return null;
    }
    totalScore += bestTermScore;
  }

  return totalScore;
}
