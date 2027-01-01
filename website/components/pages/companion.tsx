"use client";

import {
  type ReactNode,
  useCallback,
  useEffect,
  useState,
  useSyncExternalStore,
} from "react";
import { Text } from "@cloudflare/kumo/components/text";
import { useTranslations } from "next-intl";
import { CompanionEditor } from "@/components/companion-editor/index";
import {
  CompanionDictionaries,
  type CompanionDictionariesApi,
} from "@/components/companion-dictionaries/index";
import {
  type CompanionConnectionApi,
  DisconnectedOverlay,
  Overlay,
  PinCheckFailedOverlay,
  type Link,
  liveConnectionApi,
  type PinState,
  useCompanionConnection,
} from "@/components/companion-connection/index";
import { CompanionHome } from "@/components/companion-home/index";
import { CompanionInstructions } from "@/components/companion-instructions/index";
import { CompanionLogs } from "@/components/companion-logs/index";
import {
  CompanionOta,
  type CompanionOtaApi,
} from "@/components/companion-ota/index";
import { TokenPrompt } from "@/components/companion-token-prompt/index";
import { SiteTopbar } from "@/components/site-header/index";
import {
  allowPin,
  type CompanionStatus,
  type SettingsDocument,
} from "@/lib/companion";
import { TOKEN_KEY } from "@/lib/companion-token";
import {
  adoptStoredToken,
  currentHeldToken,
  remember,
  subscribeToken,
} from "@/lib/companion-token-store";

type CompanionView = "home" | "settings" | "logs" | "ota" | "dictionaries";

/** The shown view and, inside it, the open sub-page (a log file in Logs). */
type Route = { view: CompanionView; sub: string | null };

const HASH_VIEWS: Record<string, CompanionView> = {
  settings: "settings",
  logs: "logs",
  ota: "ota",
  dictionaries: "dictionaries",
};

function hashRoute(): Route | null {
  const [view, ...rest] = window.location.hash.slice(1).split("/");
  if (!Object.hasOwn(HASH_VIEWS, view)) return null;
  const sub = rest.join("/");
  if (!sub) return { view: HASH_VIEWS[view], sub: null };
  try {
    return { view: HASH_VIEWS[view], sub: decodeURIComponent(sub) };
  } catch {
    return null;
  }
}

function routeUrl(route: Route): string {
  if (route.view === "home") {
    return `${window.location.pathname}${window.location.search}`;
  }
  const sub = route.sub === null ? "" : `/${encodeURIComponent(route.sub)}`;
  return `#${route.view}${sub}`;
}

export function CompanionPage({
  token,
  settings,
  status,
  view: initialView = "home",
  otaApi,
  dictionariesApi,
  connection,
  onToken,
}: {
  token?: string;
  settings?: SettingsDocument;
  status?: CompanionStatus;
  view?: CompanionView;
  otaApi?: CompanionOtaApi;
  dictionariesApi?: CompanionDictionariesApi;
  connection?: CompanionConnectionApi;
  onToken?: (token: string) => void;
}) {
  const { route, navigate, up } = useRouteHistory(initialView);
  const view = route.view;
  const [pinRevision, setPinRevision] = useState(0);
  const [installSession, setInstallSession] = useState<number | null>(null);
  const live = useCompanionConnection(connection ?? null, token, pinRevision);
  const { session: liveSession, handOff: handOffConnection, retryPin } = live;
  const shown = status ?? live.status;
  const link: Link = connection ? live.link : { state: "connected" };
  const pin: PinState = connection ? live.pin : "unknown";
  const absent = link.state === "lost" && !live.seen;
  const otaTargetVisible =
    installSession !== null && installSession === liveSession && view === "ota";
  const submitToken = onToken
    ? (next: string) => {
        allowPin(next);
        onToken(next);
        setPinRevision((revision) => revision + 1);
      }
    : undefined;
  const handOff = useCallback(() => {
    setInstallSession(liveSession);
    handOffConnection();
  }, [liveSession, handOffConnection]);

  let overlay: ReactNode = null;
  if (link.state === "lost" && live.seen) {
    overlay = <DisconnectedOverlay reason={link.reason} />;
  } else if (link.state === "handedOff" && !otaTargetVisible) {
    overlay = <DisconnectedOverlay reason="otaHandOff" />;
  } else if (pin === "invalid" && token && submitToken) {
    overlay = (
      <Overlay>
        <TokenPrompt invalid onToken={submitToken} />
      </Overlay>
    );
  } else if (pin === "error" && token) {
    overlay = <PinCheckFailedOverlay onRetry={retryPin} />;
  }

  return (
    <div className="companion relative isolate flex h-dvh flex-col overflow-hidden bg-kumo-base text-kumo-default">
      <div
        className="contents"
        inert={overlay !== null}
        aria-hidden={overlay !== null}
      >
        <SiteTopbar
          current={view === "home" ? "companion" : view}
          deviceConnected={connection ? live.link.state === "connected" : false}
          onSelect={{
            companion: () => navigate({ view: "home", sub: null }),
            settings: () => navigate({ view: "settings", sub: null }),
            logs: () => navigate({ view: "logs", sub: null }),
            ota: () => navigate({ view: "ota", sub: null }),
            dictionaries: () => navigate({ view: "dictionaries", sub: null }),
          }}
        />
        <main className="flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden">
          <CompanionBody
            settings={settings}
            status={shown}
            absent={absent}
            token={token}
            view={view}
            sub={route.sub}
            otaApi={otaApi}
            dictionariesApi={dictionariesApi}
            onSettings={() => navigate({ view: "settings", sub: null })}
            onLogs={() => navigate({ view: "logs", sub: null })}
            onOta={() => navigate({ view: "ota", sub: null })}
            onDictionaries={() => navigate({ view: "dictionaries", sub: null })}
            onOpenSub={(sub) => navigate({ view, sub })}
            onCloseSub={up}
            onToken={submitToken}
            onTokenRejected={live.rejectPin}
            onHandOff={handOff}
          />
        </main>
      </div>
      {overlay}
    </div>
  );
}

/**
 * Keeps the shown view and sub-page in the URL hash so the browser's Back and
 * Forward move between them. Each move pushes one history entry; Home has no
 * hash. `up` leaves a sub-page: it goes back in history when that entry was
 * pushed from the parent, so the in-app and browser Back buttons agree.
 */
function useRouteHistory(initialView: CompanionView): {
  route: Route;
  navigate: (next: Route) => void;
  up: () => void;
} {
  const [route, setRoute] = useState<Route>({ view: initialView, sub: null });

  useEffect(() => {
    function showUrlRoute() {
      setRoute(hashRoute() ?? { view: "home", sub: null });
    }
    if (hashRoute()) showUrlRoute();
    window.addEventListener("popstate", showUrlRoute);
    window.addEventListener("hashchange", showUrlRoute);
    return () => {
      window.removeEventListener("popstate", showUrlRoute);
      window.removeEventListener("hashchange", showUrlRoute);
    };
  }, []);

  const navigate = useCallback(
    (next: Route) => {
      if (next.view === route.view && next.sub === route.sub) return;
      const fromParent =
        next.view === route.view && route.sub === null && next.sub !== null;
      window.history.pushState({ fromParent }, "", routeUrl(next));
      setRoute(next);
    },
    [route],
  );

  const up = useCallback(() => {
    if (route.sub === null) return;
    const state: unknown = window.history.state;
    if (
      typeof state === "object" &&
      state !== null &&
      "fromParent" in state &&
      state.fromParent === true
    ) {
      window.history.back();
      return;
    }
    const parent = { view: route.view, sub: null };
    window.history.replaceState(null, "", routeUrl(parent));
    setRoute(parent);
  }, [route]);

  return { route, navigate, up };
}

function CompanionBody({
  token,
  absent,
  settings,
  status,
  view,
  sub,
  otaApi,
  dictionariesApi,
  onSettings,
  onLogs,
  onOta,
  onDictionaries,
  onOpenSub,
  onCloseSub,
  onToken,
  onTokenRejected,
  onHandOff,
}: {
  token?: string;
  settings?: SettingsDocument;
  status: CompanionStatus | null;
  absent: boolean;
  view: CompanionView;
  sub: string | null;
  otaApi?: CompanionOtaApi;
  dictionariesApi?: CompanionDictionariesApi;
  onSettings: () => void;
  onLogs: () => void;
  onOta: () => void;
  onDictionaries: () => void;
  onOpenSub: (sub: string) => void;
  onCloseSub: () => void;
  onToken?: (token: string) => void;
  onTokenRejected: () => void;
  onHandOff: () => void;
}) {
  const t = useTranslations("companion");
  let body;
  if (view === "settings" && settings) {
    body = <CompanionEditor settings={settings} />;
  } else if (absent) {
    body = <CompanionInstructions />;
  } else if (!token) {
    body = onToken ? (
      <TokenPrompt onToken={onToken} />
    ) : (
      <CompanionInstructions />
    );
  } else if (!status) {
    body = <Text variant="secondary">{t("loading")}</Text>;
  } else if (view === "settings") {
    body = <CompanionEditor token={token} onTokenRejected={onTokenRejected} />;
  } else if (view === "logs") {
    return (
      <CompanionLogs
        token={token}
        openedId={sub}
        onOpen={onOpenSub}
        onClose={onCloseSub}
        onTokenRejected={onTokenRejected}
      />
    );
  } else if (view === "ota") {
    body = (
      <CompanionOta
        token={token}
        api={otaApi}
        onTokenRejected={onTokenRejected}
        onHandOff={onHandOff}
      />
    );
  } else if (view === "dictionaries") {
    body = (
      <CompanionDictionaries
        token={token}
        api={dictionariesApi}
        onTokenRejected={onTokenRejected}
      />
    );
  } else {
    body = (
      <CompanionHome
        status={status}
        onSettings={onSettings}
        onLogs={onLogs}
        onOta={onOta}
        onDictionaries={onDictionaries}
      />
    );
  }
  return (
    <div className="flex min-h-0 flex-1 flex-col overflow-hidden px-6.5 py-8.5">
      {body}
    </div>
  );
}

export function CompanionQuery({
  connection = liveConnectionApi,
  ...page
}: Omit<Parameters<typeof CompanionPage>[0], "token" | "onToken">) {
  const token = useSyncExternalStore(
    subscribeToken,
    currentHeldToken,
    () => "",
  );

  useEffect(() => {
    function onStorage(event: StorageEvent) {
      if (event.key !== TOKEN_KEY) return;
      adoptStoredToken(
        event.newValue?.trim() ?? "",
        event.oldValue?.trim() ?? "",
      );
    }
    window.addEventListener("storage", onStorage);
    return () => {
      window.removeEventListener("storage", onStorage);
    };
  }, []);

  return (
    <CompanionPage
      {...page}
      token={token || undefined}
      onToken={remember}
      connection={connection}
    />
  );
}
