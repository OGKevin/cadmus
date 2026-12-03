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
  mainInstallBuild,
  shortSha,
  targetRequest,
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
        onHandOff?.();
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
