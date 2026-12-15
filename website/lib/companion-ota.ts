import type {
  OtaBuild,
  OtaBuildStatus,
  OtaInstallTarget,
  OtaMainBranch,
  OtaPullRequest,
  OtaStableRelease,
} from "@/lib/companion";

export const REPO_URL = "https://github.com/OGKevin/cadmus";

export type Target =
  | { kind: "stable"; release: OtaStableRelease }
  | { kind: "main"; branch: OtaMainBranch }
  | { kind: "pr"; pr: OtaPullRequest };

export function shortSha(sha: string): string {
  return sha.slice(0, 7);
}

export function relativeTime(value: string, locale: string): string {
  if (!value) return "";
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return "";
  const seconds = Math.round((date.getTime() - Date.now()) / 1000);
  const formatter = new Intl.RelativeTimeFormat(locale, { numeric: "auto" });
  const units: [Intl.RelativeTimeFormatUnit, number][] = [
    ["year", 31_536_000],
    ["month", 2_592_000],
    ["week", 604_800],
    ["day", 86_400],
    ["hour", 3_600],
    ["minute", 60],
  ];
  for (const [unit, size] of units) {
    if (Math.abs(seconds) >= size) {
      return formatter.format(Math.round(seconds / size), unit);
    }
  }
  return formatter.format(seconds, "second");
}

export function buildFinished(status: OtaBuildStatus): string {
  return status.state === "ready" || status.state === "failed"
    ? status.finished
    : "";
}

export function mainInstallBuild(branch: OtaMainBranch): OtaBuild | null {
  if (branch.status.state === "ready" && branch.status.runId) {
    return {
      runId: branch.status.runId,
      headSha: branch.headSha,
      finished: branch.status.finished,
    };
  }
  return branch.latestReady;
}

export function targetInstallable(target: Target): boolean {
  switch (target.kind) {
    case "stable":
      return target.release.comparison === "newer";
    case "main":
      return mainInstallBuild(target.branch) !== null;
    case "pr":
      return target.pr.status.state === "ready";
  }
}

export function buildStatusKey(pr: OtaPullRequest): string {
  return `${pr.number}@${pr.headSha}`;
}

/** Applies a fetched Build status to a Pull request, when one has arrived. */
export function pullRequestWithStatus(
  statuses: Record<string, OtaBuildStatus>,
  pr: OtaPullRequest,
): OtaPullRequest {
  const status = statuses[buildStatusKey(pr)];
  return status ? { ...pr, status } : pr;
}

/**
 * Target as the confirmation dialog sees it: a Pull request carries the Build
 * status fetched after its lookup, so the dialog and the install request agree.
 */
export function resolveTarget(
  target: Target,
  statuses: Record<string, OtaBuildStatus>,
): Target {
  return target.kind === "pr"
    ? { kind: "pr", pr: pullRequestWithStatus(statuses, target.pr) }
    : target;
}

/**
 * Install request for a confirmed target, or `null` while the target has no
 * ready Build. Resolves the target once, so the submitted run ID comes from the
 * same status the dialog showed.
 */
export function installRequestFor(
  target: Target,
  statuses: Record<string, OtaBuildStatus>,
): OtaInstallTarget | null {
  const resolved = resolveTarget(target, statuses);
  return targetInstallable(resolved) ? targetRequest(resolved) : null;
}

export function targetRequest(target: Target): OtaInstallTarget {
  switch (target.kind) {
    case "stable":
      return { kind: "stable", tag: target.release.tag };
    case "main": {
      const build = mainInstallBuild(target.branch);
      return {
        kind: "mainBranch",
        runId: build?.runId ?? 0,
        headSha: build?.headSha ?? "",
      };
    }
    case "pr":
      return {
        kind: "pullRequest",
        number: target.pr.number,
        runId: target.pr.status.runId,
        headSha: target.pr.headSha,
      };
  }
}
