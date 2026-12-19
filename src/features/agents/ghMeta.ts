/**
 * Shared GitHub PR/Issue state icons, URL parser, and external opener
 * used by both SessionAssets and inline Markdown entity pills.
 */
import { openExternalUrl } from "@/platform/openUrl";
import type { IconName } from "@/ui";
import type { IssueAssetState, PullRequestAssetState } from "./sessionAssetsModel";

export function prIcon(state: PullRequestAssetState): IconName {
  switch (state) {
    case "merged":
      return "github-pr-merged";
    case "closed":
      return "github-pr-closed";
    case "draft":
      return "github-pr-draft";
    case "open":
      return "github-pr-open";
  }
}

export function issueIcon(state: IssueAssetState | undefined): IconName {
  return state === "closed" ? "issue-closed" : "issue-open";
}

export interface ParsedGithubItemUrl {
  kind: "pr" | "issue";
  ownerRepo: string;
  repo: string;
  number: number;
  cacheKey: string;
}

/** Recognizes GitHub PR and Issue URLs (`https://github.com/owner/repo/pull/123` or `/issues/456`). */
export function parseGithubItemUrl(rawUrl: string): ParsedGithubItemUrl | null {
  try {
    const u = new URL(rawUrl);
    if (u.protocol !== "https:" && u.protocol !== "http:") return null;
    if (u.hostname.toLowerCase() !== "github.com") return null;
    const m = /^\/([A-Za-z0-9_.-]+)\/([A-Za-z0-9_.-]+)\/(pull|issues)\/(\d+)(?:\/|$)/.exec(u.pathname);
    if (!m) return null;
    const owner = m[1]!;
    const repo = m[2]!;
    const kind = m[3] === "pull" ? "pr" : "issue";
    const number = Number(m[4]);
    if (!Number.isSafeInteger(number) || number <= 0) return null;
    const ownerRepo = `${owner}/${repo}`;
    return {
      kind,
      ownerRepo,
      repo,
      number,
      cacheKey: `${kind}:github.com/${ownerRepo.toLowerCase()}#${number}`,
    };
  } catch {
    return null;
  }
}

/** Opens a GitHub PR or Issue in the external browser. */
export function openGithubItem(
  item: { kind: "pr" | "issue"; number: number; ownerRepo: string | null; url: string },
  _currentOwnerRepo: string | null,
) {
  void openExternalUrl(item.url);
}
