"use client";

import { Badge } from "@cloudflare/kumo/components/badge";
import { Button, LinkButton } from "@cloudflare/kumo/components/button";
import { Dialog } from "@cloudflare/kumo/components/dialog";
import { Input } from "@cloudflare/kumo/components/input";
import { Loader } from "@cloudflare/kumo/components/loader";
import { Text } from "@cloudflare/kumo/components/text";
import {
  ArrowClockwiseIcon,
  ArrowSquareOutIcon,
  CopyIcon,
  DeviceMobileIcon,
  GitBranchIcon,
  GithubLogoIcon,
  GitPullRequestIcon,
  RowsIcon,
  SquaresFourIcon,
  TagIcon,
  WarningIcon,
} from "@phosphor-icons/react";
import { useLocale, useTranslations } from "next-intl";
import {
  type ReactNode,
  useCallback,
  useEffect,
  useRef,
  useState,
} from "react";
import {
  classifyCompanionFailure,
  companionErrorCode,
  getOtaBuildStatus,
  getOtaOverview,
  getOtaPullRequest,
  getOtaSignIn,
  installOta,
  listOtaPullRequests,
  startOtaSignIn,
  type OtaBuild,
  type OtaBuildStatus,
  type OtaInstallResponse,
  type OtaInstallTarget,
  type OtaMainBranch,
  type OtaOverview,
  type OtaPullRequest,
  type OtaSignIn,
  type OtaStableRelease,
} from "@/lib/companion";
import { copyText, formatBytes } from "@/lib/companion-logs";

export type CompanionOtaApi = {
  getOverview: (token: string) => Promise<OtaOverview>;
  listPullRequests: (
    token: string,
    page: number,
  ) => Promise<{ pullRequests: OtaPullRequest[]; hasMore: boolean }>;
  getBuildStatus: (
    token: string,
    number: number,
    headSha: string,
  ) => Promise<OtaBuildStatus>;
  getPullRequest: (token: string, number: number) => Promise<OtaPullRequest>;
  startSignIn: (token: string) => Promise<OtaSignIn>;
  getSignIn: (token: string) => Promise<OtaSignIn>;
  install: (
    token: string,
    target: OtaInstallTarget,
  ) => Promise<OtaInstallResponse>;
};

const liveApi: CompanionOtaApi = {
  getOverview: getOtaOverview,
  listPullRequests: listOtaPullRequests,
  getBuildStatus: getOtaBuildStatus,
  getPullRequest: getOtaPullRequest,
  startSignIn: startOtaSignIn,
  getSignIn: getOtaSignIn,
  install: installOta,
};

const REPO_URL = "https://github.com/OGKevin/cadmus";
const DEVICE_LOGIN_URL = "https://github.com/login/device";
const AUTO_REFRESH_MS = 30_000;
const SIGN_IN_POLL_MS = 3_000;

export type Layout = "cards" | "compact";

type Target =
  | { kind: "stable"; release: OtaStableRelease }
  | { kind: "main"; branch: OtaMainBranch }
  | { kind: "pr"; pr: OtaPullRequest };

function shortSha(sha: string): string {
  return sha.slice(0, 7);
}

function relativeTime(value: string, locale: string): string {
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

function buildFinished(status: OtaBuildStatus): string {
  return status.state === "ready" || status.state === "failed"
    ? status.finished
    : "";
}

function mainInstallBuild(branch: OtaMainBranch): OtaBuild | null {
  if (branch.status.state === "ready" && branch.status.runId) {
    return {
      runId: branch.status.runId,
      headSha: branch.headSha,
      finished: branch.status.finished,
    };
  }
  return branch.latestReady;
}

function targetInstallable(target: Target): boolean {
  switch (target.kind) {
    case "stable":
      return target.release.comparison === "newer";
    case "main":
      return mainInstallBuild(target.branch) !== null;
    case "pr":
      return target.pr.status.state === "ready";
  }
}

function targetRequest(target: Target): OtaInstallTarget {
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

export function CompanionOta({
  token,
  api = liveApi,
}: {
  token: string;
  api?: CompanionOtaApi;
}) {
  const t = useTranslations("companion.ota");
  const tCommon = useTranslations("companion");
  const alive = useRef(true);
  const pagesRef = useRef(1);
  const [overview, setOverview] = useState<OtaOverview | null>(null);
  const [pulls, setPulls] = useState<OtaPullRequest[]>([]);
  const [statuses, setStatuses] = useState<Record<string, OtaBuildStatus>>({});
  const [hasMore, setHasMore] = useState(false);
  const [pages, setPages] = useState(1);
  const [signIn, setSignIn] = useState<OtaSignIn | null>(null);
  const [signInRejected, setSignInRejected] = useState(false);
  const [loaded, setLoaded] = useState(false);
  const [refreshing, setRefreshing] = useState(false);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [chosenLayout, setChosenLayout] = useState<Layout | null>(null);
  const [target, setTarget] = useState<Target | null>(null);
  const [handedOff, setHandedOff] = useState<Target | null>(null);
  const [installing, setInstalling] = useState(false);
  const [installError, setInstallError] = useState<string | null>(null);
  const [lookupError, setLookupError] = useState<string | null>(null);
  const [lookingUp, setLookingUp] = useState(false);

  const layout = chosenLayout ?? "compact";
  const signedIn = overview?.signedIn === true;

  function withStatus(pr: OtaPullRequest): OtaPullRequest {
    const status = statuses[`${pr.number}@${pr.headSha}`];
    return status ? { ...pr, status } : pr;
  }

  const shownPulls = pulls.map(withStatus);

  useEffect(() => {
    alive.current = true;
    return () => {
      alive.current = false;
    };
  }, []);

  const handleFailure = useCallback((error: unknown): string => {
    const failure = classifyCompanionFailure(error);
    if (failure.kind === "unauthorized") {
      setSignInRejected(true);
      setOverview((current) =>
        current ? { ...current, signedIn: false, mainBranch: null } : current,
      );
      setPulls([]);
      setHasMore(false);
      setSignIn(null);
      setPages(1);
      pagesRef.current = 1;
      return "";
    }
    return failure.message;
  }, []);

  const loadStatuses = useCallback(
    (entries: OtaPullRequest[]) => {
      for (const pr of entries) {
        api.getBuildStatus(token, pr.number, pr.headSha).then(
          (status) => {
            if (!alive.current) return;
            setStatuses((current) => ({
              ...current,
              [`${pr.number}@${pr.headSha}`]: status,
            }));
          },
          (error: unknown) => {
            if (!alive.current) return;
            const message = handleFailure(error);
            if (message) setLoadError(message);
          },
        );
      }
    },
    [api, token, handleFailure],
  );

  const refresh = useCallback(
    async (announce: boolean) => {
      if (announce) setRefreshing(true);
      const count = pagesRef.current;
      const listing = Promise.all(
        Array.from({ length: count }, (_, index) =>
          api.listPullRequests(token, index + 1),
        ),
      );
      listing.catch(() => undefined);
      try {
        const next = await api.getOverview(token);
        if (!alive.current) return;
        setOverview(next);
        setLoadError(null);
        if (!next.signedIn) {
          setPulls([]);
          setHasMore(false);
          setSignIn(null);
          setPages(1);
          pagesRef.current = 1;
          try {
            const pendingSignIn = await api.getSignIn(token);
            if (!alive.current) return;
            setSignIn(pendingSignIn);
          } catch (error) {
            if (!alive.current) return;
            const message = handleFailure(error);
            if (message) setLoadError(message);
          }
          return;
        }
        setSignIn(null);
        setSignInRejected(false);
        const lists = await listing;
        if (!alive.current) return;
        const listed = lists.flatMap((list) => list.pullRequests);
        setPulls(listed);
        setHasMore(lists.at(-1)?.hasMore ?? false);
        setPages(count);
        pagesRef.current = count;
        loadStatuses(listed);
      } catch (error) {
        if (!alive.current) return;
        const message = handleFailure(error);
        if (message) setLoadError(message);
      } finally {
        if (alive.current) {
          setLoaded(true);
          setRefreshing(false);
        }
      }
    },
    [api, token, handleFailure, loadStatuses],
  );

  useEffect(() => {
    void Promise.resolve().then(() => refresh(false));
  }, [refresh]);

  const pendingSignIn = !signedIn && signIn?.state === "pending";

  useEffect(() => {
    if (!pendingSignIn || handedOff) return;
    const timer = window.setInterval(() => {
      void (async () => {
        try {
          const next = await api.getSignIn(token);
          if (!alive.current) return;
          if (next.state === "signedIn") {
            await refresh(false);
          } else {
            setSignIn(next);
          }
        } catch (error) {
          if (!alive.current) return;
          const message = handleFailure(error);
          if (message) setLoadError(message);
        }
      })();
    }, SIGN_IN_POLL_MS);
    return () => window.clearInterval(timer);
  }, [pendingSignIn, handedOff, api, token, refresh, handleFailure]);

  const anyBuilding =
    overview?.mainBranch?.status.state === "building" ||
    shownPulls.some((pr) => pr.status.state === "building");

  useEffect(() => {
    if (!anyBuilding || handedOff) return;
    const timer = window.setInterval(() => {
      if (document.visibilityState === "visible") void refresh(false);
    }, AUTO_REFRESH_MS);
    return () => window.clearInterval(timer);
  }, [anyBuilding, handedOff, refresh]);

  async function loadMore() {
    const page = pages + 1;
    try {
      const list = await api.listPullRequests(token, page);
      if (!alive.current) return;
      setPulls((current) => [...current, ...list.pullRequests]);
      setHasMore(list.hasMore);
      setPages(page);
      pagesRef.current = page;
      loadStatuses(list.pullRequests);
    } catch (error) {
      if (!alive.current) return;
      const message = handleFailure(error);
      if (message) setLoadError(message);
    }
  }

  async function findPullRequest(number: number) {
    setLookingUp(true);
    setLookupError(null);
    try {
      const pr = await api.getPullRequest(token, number);
      if (!alive.current) return;
      setTarget({ kind: "pr", pr });
      loadStatuses([pr]);
    } catch (error) {
      if (!alive.current) return;
      const message = handleFailure(error);
      if (!message) return;
      setLookupError(
        companionErrorCode(error) === "not_found" ? t("findMissing") : message,
      );
    } finally {
      if (alive.current) setLookingUp(false);
    }
  }

  async function signInNow() {
    setLookupError(null);
    try {
      const next = await api.startSignIn(token);
      if (!alive.current) return;
      setSignIn(next);
      setSignInRejected(false);
    } catch (error) {
      if (!alive.current) return;
      const message = handleFailure(error);
      if (message) setLoadError(message);
    }
  }

  function installFailure(response: OtaInstallResponse): string {
    switch (response.result) {
      case "batteryTooLow":
        return t("batteryTooLow");
      case "otaRunning":
        return t("otaRunning");
      case "buildUnavailable":
        return t("buildUnavailable");
      case "insufficientSpace":
        return t("insufficientSpace", {
          required: formatBytes(response.requiredBytes),
          available: formatBytes(response.availableBytes),
        });
      default:
        return t("installFailed");
    }
  }

  async function confirmInstall() {
    if (!target) return;
    setInstalling(true);
    setInstallError(null);
    try {
      const response = await api.install(token, targetRequest(target));
      if (!alive.current) return;
      if (response.result === "ok") {
        setHandedOff(target);
        setTarget(null);
      } else {
        setInstallError(installFailure(response));
      }
    } catch (error) {
      if (!alive.current) return;
      const message = handleFailure(error);
      if (message) setInstallError(message);
      else setTarget(null);
    } finally {
      if (alive.current) setInstalling(false);
    }
  }

  function targetLabel(chosen: Target): string {
    switch (chosen.kind) {
      case "stable":
        return t("targetStable", { version: chosen.release.tag });
      case "main": {
        const build = mainInstallBuild(chosen.branch);
        return t("targetMain", {
          sha: shortSha(build?.headSha ?? chosen.branch.headSha),
        });
      }
      case "pr":
        return t("targetPr", { number: chosen.pr.number });
    }
  }

  if (handedOff) {
    return (
      <div className="mx-auto flex w-full max-w-sm flex-col items-center gap-4 pt-12 text-center">
        <DeviceMobileIcon size={48} />
        <Text as="h1" variant="heading2">
          {t("continue")}
        </Text>
        <Text variant="secondary">
          {t("continueBody", { target: targetLabel(handedOff) })}
        </Text>
      </div>
    );
  }

  if (!loaded) {
    return (
      <div className="flex min-h-0 flex-1 items-center justify-center">
        <Loader aria-label={tCommon("loading")} size="lg" />
      </div>
    );
  }

  return (
    <div className="@container min-h-0 w-full flex-1 overflow-y-auto p-1">
      <div className="mx-auto grid w-full max-w-6xl grid-cols-1 gap-6 @4xl:grid-cols-[22rem_minmax(0,1fr)] @4xl:items-start @4xl:gap-10">
        <div className="flex flex-col gap-6 @4xl:sticky @4xl:top-4">
          <header className="flex flex-col gap-1">
            <Text as="h1" variant="heading2">
              {t("title")}
            </Text>
            {overview ? (
              <Text variant="secondary" size="sm">
                {t("installed", { version: overview.installedVersion })}
              </Text>
            ) : null}
          </header>

          {loadError ? (
            <div className="flex flex-col items-start gap-2">
              <Text variant="error">{t("loadError")}</Text>
              <Text variant="secondary" size="sm">
                {loadError}
              </Text>
              <Button
                type="button"
                variant="secondary"
                onClick={() => void refresh(false)}
              >
                {tCommon("retry")}
              </Button>
            </div>
          ) : null}

          {overview ? (
            <Section icon={<TagIcon size={18} />} title={t("stableTitle")}>
              {overview.stable ? (
                <StableCard
                  release={overview.stable}
                  onInstall={() =>
                    setTarget({ kind: "stable", release: overview.stable! })
                  }
                />
              ) : (
                <Card>
                  <Text variant="secondary" size="sm">
                    {t("stableUnavailable")}
                  </Text>
                </Card>
              )}
            </Section>
          ) : null}

          {signedIn && overview?.mainBranch ? (
            <Section icon={<GitBranchIcon size={18} />} title={t("mainTitle")}>
              <MainCard
                branch={overview.mainBranch}
                onInstall={() =>
                  setTarget({ kind: "main", branch: overview.mainBranch! })
                }
              />
            </Section>
          ) : null}
        </div>

        {signedIn ? (
          <Section
            icon={<GitPullRequestIcon size={18} />}
            title={t("pullsTitle")}
            action={
              <div className="flex items-center gap-1">
                <LayoutToggle layout={layout} onChange={setChosenLayout} />
                <Button
                  disabled={refreshing}
                  icon={ArrowClockwiseIcon}
                  size="sm"
                  type="button"
                  variant="ghost"
                  onClick={() => void refresh(true)}
                >
                  {t("refresh")}
                </Button>
              </div>
            }
          >
            <PrNumberLookup
              busy={lookingUp}
              error={lookupError}
              onFind={(number) => void findPullRequest(number)}
            />
            {shownPulls.length === 0 ? (
              <Text variant="secondary" size="sm">
                {t("empty")}
              </Text>
            ) : layout === "cards" ? (
              <ul className="grid gap-3 @6xl:grid-cols-2">
                {shownPulls.map((pr) => (
                  <li key={pr.number} className="flex">
                    <PrCard
                      pr={pr}
                      onInstall={() => setTarget({ kind: "pr", pr })}
                    />
                  </li>
                ))}
              </ul>
            ) : (
              <ul className="flex flex-col divide-y divide-kumo-line rounded-xl border border-kumo-line">
                {shownPulls.map((pr) => (
                  <li key={pr.number}>
                    <PrRow
                      pr={pr}
                      onOpen={() => setTarget({ kind: "pr", pr })}
                    />
                  </li>
                ))}
              </ul>
            )}
            {hasMore ? (
              <Button
                className="self-start"
                type="button"
                variant="secondary"
                onClick={() => void loadMore()}
              >
                {t("loadMore")}
              </Button>
            ) : shownPulls.length > 0 ? (
              <Text variant="secondary" size="sm">
                {t("noMore")}
              </Text>
            ) : null}
          </Section>
        ) : (
          <SignInCard
            signIn={signIn}
            rejected={signInRejected}
            onStart={() => void signInNow()}
          />
        )}
      </div>

      {target ? (
        <ConfirmDialog
          target={
            target.kind === "pr"
              ? { kind: "pr", pr: withStatus(target.pr) }
              : target
          }
          layout={layout}
          label={targetLabel(target)}
          error={installError}
          installing={installing}
          onCancel={() => {
            setTarget(null);
            setInstallError(null);
          }}
          onConfirm={() => void confirmInstall()}
        />
      ) : null}
    </div>
  );
}

function LayoutToggle({
  layout,
  onChange,
}: {
  layout: Layout;
  onChange: (layout: Layout) => void;
}) {
  const t = useTranslations("companion.ota");
  return (
    <div
      aria-label={t("layout")}
      className="flex rounded-lg border border-kumo-line p-0.5"
      role="group"
    >
      <Button
        aria-label={t("compactRows")}
        aria-pressed={layout === "compact"}
        icon={RowsIcon}
        shape="square"
        size="sm"
        type="button"
        variant={layout === "compact" ? "secondary" : "ghost"}
        onClick={() => onChange("compact")}
      />
      <Button
        aria-label={t("cards")}
        aria-pressed={layout === "cards"}
        icon={SquaresFourIcon}
        shape="square"
        size="sm"
        type="button"
        variant={layout === "cards" ? "secondary" : "ghost"}
        onClick={() => onChange("cards")}
      />
    </div>
  );
}

function Section({
  icon,
  title,
  action,
  children,
}: {
  icon: ReactNode;
  title: string;
  action?: ReactNode;
  children: ReactNode;
}) {
  return (
    <section className="flex flex-col gap-3">
      <div className="flex items-center gap-2">
        {icon}
        <Text as="h2" variant="heading3">
          {title}
        </Text>
        {action ? <div className="ml-auto">{action}</div> : null}
      </div>
      {children}
    </section>
  );
}

function Card({ children }: { children: ReactNode }) {
  return (
    <div className="flex w-full min-w-0 flex-col gap-3 rounded-xl border border-kumo-line p-4">
      {children}
    </div>
  );
}

function StableCard({
  release,
  onInstall,
}: {
  release: OtaStableRelease;
  onInstall: () => void;
}) {
  const t = useTranslations("companion.ota");
  const note = {
    newer: t("releaseNewer"),
    equal: t("releaseEqual"),
    older: t("releaseOlder"),
    incomparable: t("releaseIncomparable"),
    unspecified: t("releaseIncomparable"),
  }[release.comparison];
  return (
    <Card>
      <div className="flex flex-wrap items-center gap-2">
        <Text>{release.tag}</Text>
        {release.comparison === "newer" ? (
          <Badge variant="success">{t("updateAvailable")}</Badge>
        ) : (
          <Badge variant="secondary">{t("upToDate")}</Badge>
        )}
        <Badge variant="outline">{t("noSignInNeeded")}</Badge>
      </div>
      <Text variant="secondary" size="sm">
        {note}
      </Text>
      <div className="flex flex-wrap gap-2">
        <Button
          disabled={release.comparison !== "newer"}
          type="button"
          onClick={onInstall}
        >
          {t("install")}
        </Button>
        <LinkButton
          external
          href={`${REPO_URL}/releases/tag/${release.tag}`}
          icon={ArrowSquareOutIcon}
          variant="ghost"
        >
          {t("releaseNotes")}
        </LinkButton>
      </div>
    </Card>
  );
}

function MainCard({
  branch,
  onInstall,
}: {
  branch: OtaMainBranch;
  onInstall: () => void;
}) {
  const t = useTranslations("companion.ota");
  const locale = useLocale();
  const build = mainInstallBuild(branch);
  return (
    <Card>
      <div className="flex flex-wrap items-center gap-2">
        <Text>{branch.commit}</Text>
        <StatusBadge status={branch.status} />
      </div>
      <Text variant="secondary" size="sm">
        <code className="break-all">{branch.headSha}</code>
      </Text>
      <BuildProgress status={branch.status} />
      {branch.status.state !== "ready" && branch.latestReady ? (
        <Text variant="secondary" size="sm">
          {t("latestReady", {
            sha: shortSha(branch.latestReady.headSha),
            time: relativeTime(branch.latestReady.finished, locale),
          })}
        </Text>
      ) : null}
      <div className="flex flex-wrap gap-2">
        <Button disabled={!build} type="button" onClick={onInstall}>
          {build
            ? t("installBuild", { sha: shortSha(build.headSha) })
            : t("install")}
        </Button>
        <LinkButton
          external
          href={`${REPO_URL}/commit/${branch.headSha}`}
          icon={ArrowSquareOutIcon}
          variant="ghost"
        >
          {t("commit")}
        </LinkButton>
      </div>
    </Card>
  );
}

function PrCard({
  pr,
  onInstall,
}: {
  pr: OtaPullRequest;
  onInstall: () => void;
}) {
  const t = useTranslations("companion.ota");
  const locale = useLocale();
  const [expanded, setExpanded] = useState(false);
  return (
    <Card>
      <div className="flex min-w-0 flex-col gap-1">
        <a
          className="font-medium hover:underline"
          href={`${REPO_URL}/pull/${pr.number}`}
          rel="noreferrer"
          target="_blank"
        >
          #{pr.number} {pr.title}
        </a>
        <Text variant="secondary" size="sm">
          {t("updated", {
            author: pr.author,
            time: relativeTime(pr.updated, locale),
            sha: shortSha(pr.headSha),
          })}
        </Text>
      </div>
      <PrBadges pr={pr} />
      <div>
        <p
          className={`whitespace-pre-line text-sm text-kumo-subtle ${expanded ? "" : "line-clamp-3"}`}
        >
          {pr.description}
        </p>
        <button
          className="text-sm text-kumo-link"
          type="button"
          onClick={() => setExpanded(!expanded)}
        >
          {expanded ? t("less") : t("more")}
        </button>
      </div>
      <BuildProgress status={pr.status} />
      <div className="flex flex-wrap gap-2">
        <Button
          disabled={pr.status.state !== "ready"}
          type="button"
          onClick={onInstall}
        >
          {t("install")}
        </Button>
        <LinkButton
          external
          href={`${REPO_URL}/pull/${pr.number}`}
          icon={ArrowSquareOutIcon}
          variant="ghost"
        >
          {t("openOnGitHub")}
        </LinkButton>
      </div>
    </Card>
  );
}

function PrRow({ pr, onOpen }: { pr: OtaPullRequest; onOpen: () => void }) {
  const t = useTranslations("companion.ota");
  const locale = useLocale();
  return (
    <div className="flex items-start gap-1">
      <button
        className="flex min-w-0 flex-1 flex-col gap-1 p-3 text-left hover:bg-kumo-tint"
        type="button"
        onClick={onOpen}
      >
        <span className="flex min-w-0 items-center gap-2">
          <StatusDot status={pr.status} />
          <span className="truncate font-medium">
            #{pr.number} {pr.title}
          </span>
        </span>
        <span className="flex flex-wrap items-center gap-1.5 pl-4">
          <PrBadges pr={pr} />
          <Text variant="secondary" size="sm">
            {t("byAuthor", {
              author: pr.author,
              time: relativeTime(pr.updated, locale),
            })}
          </Text>
          <code className="text-xs text-kumo-subtle">
            {shortSha(pr.headSha)}
          </code>
        </span>
      </button>
      <a
        aria-label={t("openOnGitHub")}
        className="p-3 text-kumo-subtle hover:text-kumo-default"
        href={`${REPO_URL}/pull/${pr.number}`}
        rel="noreferrer"
        target="_blank"
      >
        <ArrowSquareOutIcon size={16} />
      </a>
    </div>
  );
}

function PrBadges({ pr }: { pr: OtaPullRequest }) {
  const t = useTranslations("companion.ota");
  return (
    <div className="flex flex-wrap items-center gap-1.5">
      <StatusBadge status={pr.status} />
      {pr.draft ? <Badge variant="outline">{t("draft")}</Badge> : null}
      {pr.fork ? <Badge variant="warning">{t("fork")}</Badge> : null}
      {pr.state === "closed" || pr.state === "merged" ? (
        <Badge variant="secondary">{t("closed")}</Badge>
      ) : null}
    </div>
  );
}

function StatusBadge({ status }: { status: OtaBuildStatus }) {
  const t = useTranslations("companion.ota");
  switch (status.state) {
    case "ready":
      return <Badge variant="success">{t("ready")}</Badge>;
    case "building":
      return <Badge variant="info">{t("building")}</Badge>;
    case "failed":
      return <Badge variant="error">{t("buildFailed")}</Badge>;
    case "unspecified":
      return (
        <span className="flex items-center gap-1.5 text-sm text-kumo-subtle">
          <Loader aria-label={t("statusLoading")} size="sm" />
          {t("statusLoading")}
        </span>
      );
    case "none":
      return (
        <Badge variant="secondary">
          {status.reason === "expired"
            ? t("buildExpired")
            : status.reason === "waiting"
              ? t("waitingToBuild")
              : t("noBuild")}
        </Badge>
      );
  }
}

function StatusDot({ status }: { status: OtaBuildStatus }) {
  const color = {
    ready: "bg-kumo-success",
    building: "bg-kumo-info animate-pulse",
    failed: "bg-kumo-danger",
    none: "bg-kumo-badge-neutral",
    unspecified: "bg-kumo-badge-neutral animate-pulse",
  }[status.state];
  return (
    <span aria-hidden className={`size-2 shrink-0 rounded-full ${color}`} />
  );
}

function BuildProgress({ status }: { status: OtaBuildStatus }) {
  const t = useTranslations("companion.ota");
  const locale = useLocale();
  if (status.state === "building") {
    const percent =
      status.stepsTotal > 0
        ? Math.round((status.stepsDone / status.stepsTotal) * 100)
        : 0;
    return (
      <div className="flex flex-col gap-1">
        <div
          aria-valuemax={status.stepsTotal}
          aria-valuemin={0}
          aria-valuenow={status.stepsDone}
          className="h-2 overflow-hidden rounded-full bg-kumo-fill"
          role="progressbar"
        >
          <div
            className="h-full bg-kumo-info"
            style={{ width: `${percent}%` }}
          />
        </div>
        <Text variant="secondary" size="sm">
          {t("step", {
            done: status.stepsDone,
            total: status.stepsTotal,
            time: relativeTime(status.started, locale),
          })}
        </Text>
      </div>
    );
  }
  if (status.state === "unspecified") return null;
  const text =
    status.state === "ready"
      ? t("built", { time: relativeTime(buildFinished(status), locale) })
      : status.state === "failed"
        ? t("buildFailedAt", {
            time: relativeTime(buildFinished(status), locale),
          })
        : status.reason === "expired"
          ? t("expiredNote")
          : status.reason === "waiting"
            ? t("pendingNote")
            : t("skippedNote");
  return (
    <Text variant="secondary" size="sm">
      {text}
    </Text>
  );
}

function PrNumberLookup({
  busy,
  error,
  onFind,
}: {
  busy: boolean;
  error: string | null;
  onFind: (number: number) => void;
}) {
  const t = useTranslations("companion.ota");
  const [draft, setDraft] = useState("");
  return (
    <form
      className="flex flex-col gap-1"
      onSubmit={(event) => {
        event.preventDefault();
        const number = Number(draft);
        if (!number) return;
        onFind(number);
      }}
    >
      <div className="flex gap-2">
        <Input
          aria-label={t("findPlaceholder")}
          className="flex-1"
          inputMode="numeric"
          placeholder={t("findPlaceholder")}
          value={draft}
          onChange={(event) => setDraft(event.target.value.replace(/\D/g, ""))}
        />
        <Button disabled={!draft || busy} type="submit" variant="secondary">
          {t("find")}
        </Button>
      </div>
      {error ? (
        <Text variant="error" size="sm">
          {error}
        </Text>
      ) : null}
    </form>
  );
}

function SignInCard({
  signIn,
  rejected,
  onStart,
}: {
  signIn: OtaSignIn | null;
  rejected: boolean;
  onStart: () => void;
}) {
  const t = useTranslations("companion.ota");
  const locale = useLocale();
  const [copied, setCopied] = useState(false);
  const pending = signIn?.state === "pending";

  async function copyAndOpen() {
    const code = signIn?.userCode ?? "";
    const copying = copyText(code);
    window.open(
      signIn?.verificationUri || DEVICE_LOGIN_URL,
      "_blank",
      "noopener,noreferrer",
    );
    setCopied(await copying);
  }

  const message =
    signIn?.state === "expired"
      ? t("signInExpired")
      : signIn?.state === "failed"
        ? t("signInFailed", {
            message: signIn.message || t("installFailed"),
          })
        : rejected
          ? t("signInRejected")
          : t("signInIntro");

  return (
    <Section icon={<GithubLogoIcon size={18} />} title={t("signInTitle")}>
      <Card>
        {pending ? (
          <>
            <Text>{t("signInPending")}</Text>
            <div className="flex items-center gap-3">
              <code className="rounded-lg bg-kumo-tint px-3 py-2 text-2xl tracking-widest">
                {signIn.userCode}
              </code>
              <Button
                icon={CopyIcon}
                type="button"
                variant="secondary"
                onClick={() => {
                  void copyText(signIn.userCode).then(setCopied);
                }}
              >
                {copied ? t("copied") : t("copy")}
              </Button>
            </div>
            <div className="flex flex-wrap gap-2">
              <Button
                icon={ArrowSquareOutIcon}
                type="button"
                variant="secondary"
                onClick={() => void copyAndOpen()}
              >
                {t("copyAndOpen")}
              </Button>
            </div>
            <div className="flex items-center gap-2">
              <Loader size="sm" />
              <Text variant="secondary" size="sm">
                {t("waiting", {
                  time: relativeTime(signIn.expiresAt, locale),
                })}
              </Text>
            </div>
          </>
        ) : (
          <>
            <Text>{message}</Text>
            <Button icon={GithubLogoIcon} type="button" onClick={onStart}>
              {signIn?.state === "expired" ||
              signIn?.state === "failed" ||
              rejected
                ? t("signInAgain")
                : t("signIn")}
            </Button>
          </>
        )}
      </Card>
    </Section>
  );
}

function ConfirmDialog({
  target,
  layout,
  label,
  error,
  installing,
  onCancel,
  onConfirm,
}: {
  target: Target;
  layout: Layout;
  label: string;
  error: string | null;
  installing: boolean;
  onCancel: () => void;
  onConfirm: () => void;
}) {
  const t = useTranslations("companion.ota");
  const tCommon = useTranslations("companion");
  const pr = target.kind === "pr" ? target.pr : undefined;
  const installable = targetInstallable(target);
  return (
    <Dialog.Root
      open
      onOpenChange={(next) => {
        if (!next && !installing) onCancel();
      }}
    >
      <Dialog className="flex flex-col gap-4 p-6" size="lg">
        <Dialog.Title className="text-lg font-semibold">
          {installable
            ? t("confirmTitle", { target: label })
            : t("confirmTitlePr", { number: pr?.number ?? 0 })}
        </Dialog.Title>
        <Dialog.Description className="sr-only">{label}</Dialog.Description>
        {pr ? (
          <div className="flex flex-col gap-2">
            <Text>{pr.title}</Text>
            <Text variant="secondary" size="sm">
              @{pr.author} · <code>{shortSha(pr.headSha)}</code>
            </Text>
            <PrBadges pr={pr} />
            {layout === "compact" ? (
              <>
                <p className="line-clamp-6 whitespace-pre-line text-sm text-kumo-subtle">
                  {pr.description}
                </p>
                <BuildProgress status={pr.status} />
              </>
            ) : null}
            {pr.fork && installable ? (
              <div className="flex gap-2 rounded-lg bg-kumo-warning-tint p-3 text-sm text-kumo-warning">
                <WarningIcon className="shrink-0" size={18} />
                <span>{t("forkWarning", { author: pr.author })}</span>
              </div>
            ) : null}
          </div>
        ) : null}
        {installable ? (
          <Text variant="secondary" size="sm">
            {t("handOffNote")}
          </Text>
        ) : null}
        {error ? (
          <Text variant="error" size="sm">
            {error}
          </Text>
        ) : null}
        <div className="flex flex-wrap justify-end gap-2">
          {pr ? (
            <LinkButton
              external
              href={`${REPO_URL}/pull/${pr.number}`}
              icon={ArrowSquareOutIcon}
              variant="ghost"
            >
              {t("github")}
            </LinkButton>
          ) : null}
          <Button
            disabled={installing}
            type="button"
            variant="secondary"
            onClick={onCancel}
          >
            {installable ? tCommon("cancel") : t("close")}
          </Button>
          {installable ? (
            <Button disabled={installing} type="button" onClick={onConfirm}>
              {t("installAndHandOff")}
            </Button>
          ) : null}
        </div>
        {installing ? (
          <Text variant="secondary" size="sm">
            {t("installing")}
          </Text>
        ) : null}
      </Dialog>
    </Dialog.Root>
  );
}
