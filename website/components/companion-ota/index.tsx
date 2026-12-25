"use client";

import { Button } from "@cloudflare/kumo/components/button";
import { Loader } from "@cloudflare/kumo/components/loader";
import { Text } from "@cloudflare/kumo/components/text";
import {
  ArrowClockwiseIcon,
  DeviceMobileIcon,
  GitBranchIcon,
  GitPullRequestIcon,
  TagIcon,
} from "@phosphor-icons/react";
import { useTranslations } from "next-intl";
import { useCallback, useEffect, useRef, useState } from "react";
import { ScrollArea } from "@/components/scroll-area";
import { Section } from "@/components/section";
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
  type OtaBuildStatus,
  type OtaInstallResponse,
  type OtaInstallTarget,
  type OtaOverview,
  type OtaPullRequest,
  type OtaSignIn,
} from "@/lib/companion";
import { formatBytes } from "@/lib/companion-logs";
import {
  buildStatusKey,
  installRequestFor,
  mainInstallBuild,
  pullRequestWithStatus,
  resolveTarget,
  shortSha,
  type Target,
} from "@/lib/companion-ota";
import { Card } from "./card";
import { PrCard, PrRow, StableCard, MainCard } from "./cards";
import { ConfirmDialog } from "./confirm-dialog";
import { LayoutToggle, type Layout } from "./layout-toggle";
import { PrNumberLookup } from "./pr-lookup";
import { SignInCard } from "./sign-in";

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
    force: boolean,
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
const AUTO_REFRESH_MS = 30_000;
const SIGN_IN_POLL_MS = 3_000;

export function CompanionOta({
  token,
  api = liveApi,
  onTokenRejected,
  onHandOff,
}: {
  token: string;
  api?: CompanionOtaApi;
  onTokenRejected?: () => void;
  onHandOff?: () => void;
}) {
  const t = useTranslations("companion.ota");
  const tCommon = useTranslations("companion");
  const alive = useRef(true);
  const pagesRef = useRef(1);
  const pendingTargetRef = useRef<Target | null>(null);
  const targetRef = useRef<Target | null>(null);
  const loadingMoreRef = useRef(false);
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
  const [loadingMore, setLoadingMore] = useState(false);
  const [handedOff, setHandedOff] = useState<Target | null>(null);
  const [installing, setInstalling] = useState(false);
  const [installError, setInstallError] = useState<string | null>(null);
  const [lookupError, setLookupError] = useState<string | null>(null);
  const [lookingUp, setLookingUp] = useState(false);

  const layout = chosenLayout ?? "compact";
  const signedIn = overview?.signedIn === true;

  const shownPulls = pulls.map((pr) => pullRequestWithStatus(statuses, pr));

  useEffect(() => {
    alive.current = true;
    return () => {
      alive.current = false;
    };
  }, []);

  useEffect(() => {
    targetRef.current = target;
  }, [target]);

  const handleFailure = useCallback(
    (error: unknown): string => {
      const failure = classifyCompanionFailure(error);
      if (failure.kind === "unauthorized") {
        onTokenRejected?.();
        return "";
      }
      if (companionErrorCode(error) === "failed_precondition") {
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
    },
    [onTokenRejected],
  );

  const loadStatuses = useCallback(
    (entries: OtaPullRequest[], force = false) => {
      for (const pr of entries) {
        api.getBuildStatus(token, pr.number, pr.headSha, force).then(
          (status) => {
            if (!alive.current) return;
            setStatuses((current) => ({
              ...current,
              [buildStatusKey(pr)]: status,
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
        if (pagesRef.current !== count) return;
        const listed = lists.flatMap((list) => list.pullRequests);
        setPulls(listed);
        setHasMore(lists.at(-1)?.hasMore ?? false);
        setPages(count);
        pagesRef.current = count;
        loadStatuses(listed, announce);
        const dialogTarget = targetRef.current;
        if (
          dialogTarget?.kind === "pr" &&
          !listed.some(
            (pr) => buildStatusKey(pr) === buildStatusKey(dialogTarget.pr),
          )
        ) {
          loadStatuses([dialogTarget.pr], announce);
        }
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

  const reopenPendingTarget = useCallback(async () => {
    const pending = pendingTargetRef.current;
    if (!pending) return;
    if (pending.kind === "pr") {
      try {
        const status = await api.getBuildStatus(
          token,
          pending.pr.number,
          pending.pr.headSha,
          true,
        );
        if (!alive.current) return;
        setStatuses((current) => ({
          ...current,
          [buildStatusKey(pending.pr)]: status,
        }));
      } catch (error) {
        if (!alive.current) return;
        const message = handleFailure(error);
        if (message) setLoadError(message);
        return;
      }
    }
    if (!alive.current) return;
    pendingTargetRef.current = null;
    setTarget(pending);
  }, [api, token, handleFailure]);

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
            await reopenPendingTarget();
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
  }, [
    pendingSignIn,
    handedOff,
    api,
    token,
    refresh,
    handleFailure,
    reopenPendingTarget,
  ]);

  const resolvedTarget = target ? resolveTarget(target, statuses) : null;
  const anyBuilding =
    overview?.mainBranch?.status.state === "building" ||
    shownPulls.some((pr) => pr.status.state === "building") ||
    (resolvedTarget?.kind === "pr"
      ? resolvedTarget.pr.status.state === "building"
      : resolvedTarget?.kind === "main"
        ? resolvedTarget.branch.status.state === "building"
        : false);

  useEffect(() => {
    if (!anyBuilding || handedOff) return;
    const timer = window.setInterval(() => {
      if (document.visibilityState === "visible") void refresh(false);
    }, AUTO_REFRESH_MS);
    return () => window.clearInterval(timer);
  }, [anyBuilding, handedOff, refresh]);

  function openTarget(next: Target) {
    pendingTargetRef.current = null;
    setTarget(next);
  }

  async function loadMore() {
    if (loadingMoreRef.current) return;
    loadingMoreRef.current = true;
    setLoadingMore(true);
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
    } finally {
      loadingMoreRef.current = false;
      if (alive.current) setLoadingMore(false);
    }
  }

  async function findPullRequest(number: number) {
    setLookingUp(true);
    setLookupError(null);
    try {
      const pr = await api.getPullRequest(token, number);
      if (!alive.current) return;
      openTarget({ kind: "pr", pr });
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
      if (next.state === "signedIn") {
        await refresh(false);
        await reopenPendingTarget();
        return;
      }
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
      let nextStatuses = statuses;
      if (target.kind === "pr") {
        const status = await api.getBuildStatus(
          token,
          target.pr.number,
          target.pr.headSha,
          true,
        );
        if (!alive.current) return;
        nextStatuses = {
          ...statuses,
          [buildStatusKey(target.pr)]: status,
        };
        setStatuses(nextStatuses);
      }
      const request = installRequestFor(target, nextStatuses);
      if (!request) {
        setInstallError(t("buildUnavailable"));
        return;
      }
      const response = await api.install(token, request);
      if (!alive.current) return;
      if (response.result === "ok") {
        setHandedOff(resolveTarget(target, nextStatuses));
        setTarget(null);
        onHandOff?.();
      } else {
        setInstallError(installFailure(response));
      }
    } catch (error) {
      if (!alive.current) return;
      const message = handleFailure(error);
      if (message) {
        setInstallError(message);
      } else {
        pendingTargetRef.current = target;
        setTarget(null);
      }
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
    <ScrollArea
      className="w-full flex-1"
      contentClassName="@container p-1"
      edge="gutter"
    >
      <div className="mx-auto grid w-full max-w-6xl grid-cols-1 gap-6 @4xl:grid-cols-[22rem_minmax(0,1fr)] @4xl:items-start @4xl:gap-10">
        <div className="flex flex-col gap-6 @4xl:sticky @4xl:top-5">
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
                    openTarget({ kind: "stable", release: overview.stable! })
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
                  openTarget({ kind: "main", branch: overview.mainBranch! })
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
                      onInstall={() => openTarget({ kind: "pr", pr })}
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
                      onOpen={() => openTarget({ kind: "pr", pr })}
                    />
                  </li>
                ))}
              </ul>
            )}
            {hasMore ? (
              <Button
                className="self-start"
                disabled={loadingMore}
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
          target={resolvedTarget ?? target}
          layout={layout}
          label={targetLabel(target)}
          error={installError}
          installing={installing}
          onCancel={() => {
            pendingTargetRef.current = null;
            setTarget(null);
            setInstallError(null);
          }}
          onConfirm={() => void confirmInstall()}
        />
      ) : null}
    </ScrollArea>
  );
}
