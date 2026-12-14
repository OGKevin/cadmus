"use client";

import {
  type ReactNode,
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import { Text } from "@cloudflare/kumo/components/text";
import { Button } from "@cloudflare/kumo/components/button";
import { useTranslations } from "next-intl";
import {
  attachPinGate,
  checkPin,
  clearPinCheck,
  confirmPin,
  currentPinSession,
  failPinGate,
  isPinRejected,
  isUnauthorized,
  markPinRejected,
  onPinRejected,
  startPinSession,
  watchCompanion,
  type CompanionEvent,
  type CompanionStatus,
  type GoodbyeReason,
} from "@/lib/companion";
import { forgetStoredPin } from "@/lib/companion-token-store";

export type CompanionConnectionApi = {
  watch: (
    onEvent: (event: CompanionEvent) => void,
    signal?: AbortSignal,
  ) => Promise<void>;
  checkPin: (token: string) => Promise<void>;
};

export const liveConnectionApi: CompanionConnectionApi = {
  watch: watchCompanion,
  checkPin,
};

export type PinState = "unknown" | "valid" | "invalid" | "error";

export type Link =
  | { state: "connecting" }
  | { state: "connected" }
  | { state: "lost"; reason: GoodbyeReason | null }
  | { state: "handedOff" };

const silenceMs = 15_000;
const retryMs = 2_000;
const pinCheckRetryDelays = [500, 1_000];

export function useCompanionConnection(
  api: CompanionConnectionApi | null,
  token: string | undefined,
  revision: number,
) {
  const [status, setStatus] = useState<CompanionStatus | null>(null);
  const [link, setLink] = useState<Link>({ state: "connecting" });
  const [pin, setPin] = useState<PinState>("unknown");
  const [session, setSession] = useState(0);
  const [seen, setSeen] = useState(false);
  const handedOff = useRef(false);

  useLayoutEffect(() => {
    if (!api) return;
    return attachPinGate();
  }, [api]);

  useEffect(() => {
    if (!api) return;
    const source = api;
    let stopped = false;
    let current: AbortController | null = null;
    let silence = 0;
    let retry = 0;
    let reason: GoodbyeReason | null = null;

    function finish() {
      window.clearTimeout(silence);
      current?.abort();
      current = null;
      setLink(
        handedOff.current ? { state: "handedOff" } : { state: "lost", reason },
      );
      retry = window.setTimeout(connect, retryMs);
    }

    function end(attempt: AbortController) {
      if (stopped || attempt !== current) return;
      finish();
    }

    function arm(attempt: AbortController) {
      window.clearTimeout(silence);
      silence = window.setTimeout(() => end(attempt), silenceMs);
    }

    function connect() {
      window.clearTimeout(retry);
      if (stopped || current) return;
      const attempt = new AbortController();
      current = attempt;
      arm(attempt);
      source
        .watch((event) => {
          if (attempt.signal.aborted) return;
          arm(attempt);
          if (event.kind === "status") {
            handedOff.current = false;
            reason = null;
            setStatus(event.status);
            setLink({ state: "connected" });
            startPinSession();
            setSession((count) => count + 1);
            setSeen(true);
          } else if (event.kind === "goodbye") {
            if (event.reason === "otaHandOff") handedOff.current = true;
            reason = event.reason;
            end(attempt);
          }
        }, attempt.signal)
        .then(
          () => end(attempt),
          () => end(attempt),
        );
    }

    function onVisible() {
      if (document.visibilityState === "visible") connect();
    }

    document.addEventListener("visibilitychange", onVisible);
    connect();
    return () => {
      stopped = true;
      window.clearTimeout(silence);
      window.clearTimeout(retry);
      current?.abort();
      document.removeEventListener("visibilitychange", onVisible);
    };
  }, [api]);

  useEffect(() => {
    if (!api || !token || session === 0 || isPinRejected(token)) return;
    const source = api;
    const checkedPin = token;
    const checkedSession = currentPinSession();
    let cancelled = false;
    let retryTimer = 0;

    function fail(error: unknown, retryIndex: number) {
      if (cancelled) return;
      if (isUnauthorized(error)) {
        markPinRejected(checkedPin);
        setPin("invalid");
        return;
      }
      const delay = pinCheckRetryDelays[retryIndex];
      if (delay === undefined) {
        clearPinCheck(checkedPin);
        failPinGate();
        setPin("error");
        return;
      }
      clearPinCheck(checkedPin);
      retryTimer = window.setTimeout(() => {
        if (!cancelled) void attempt(retryIndex + 1);
      }, delay);
    }

    async function attempt(retryIndex: number) {
      try {
        await source.checkPin(checkedPin);
        if (cancelled) return;
        confirmPin(checkedPin, checkedSession);
        setPin("valid");
      } catch (error) {
        fail(error, retryIndex);
      }
    }

    void attempt(0);
    return () => {
      cancelled = true;
      window.clearTimeout(retryTimer);
    };
  }, [api, token, session, revision]);

  useEffect(() => {
    if (!api || !token) return;
    return onPinRejected((rejected) => {
      if (rejected !== token) return;
      forgetStoredPin(rejected);
      setPin("invalid");
    });
  }, [api, token]);

  const rejectPin = useCallback(() => {
    if (token) markPinRejected(token);
  }, [token]);
  const retryPin = useCallback(() => {
    if (token) clearPinCheck(token);
    setPin("unknown");
    setSession((count) => count + 1);
  }, [token]);
  const handOff = useCallback(() => {
    handedOff.current = true;
    setLink({ state: "handedOff" });
  }, []);

  return { status, seen, link, pin, session, rejectPin, retryPin, handOff };
}

const disconnectMessages: Partial<
  Record<
    GoodbyeReason,
    "stopped" | "sleep" | "pinLockout" | "usbShare" | "otaHandOff"
  >
> = {
  stopped: "stopped",
  sleep: "sleep",
  pinLockout: "pinLockout",
  usbShare: "usbShare",
  otaHandOff: "otaHandOff",
};

export function DisconnectedOverlay({
  reason,
}: {
  reason: GoodbyeReason | null;
}) {
  const t = useTranslations("companion.connection");
  const key = (reason && disconnectMessages[reason]) || "lost";
  return (
    <Overlay>
      <Text>{t(key)}</Text>
    </Overlay>
  );
}

export function PinCheckFailedOverlay({ onRetry }: { onRetry: () => void }) {
  const t = useTranslations("companion.connection");
  return (
    <Overlay>
      <div className="flex flex-col items-start gap-4">
        <Text>{t("pinCheckFailed")}</Text>
        <Button onClick={onRetry} variant="primary">
          {t("retry")}
        </Button>
      </div>
    </Overlay>
  );
}

export function Overlay({ children }: { children: ReactNode }) {
  return (
    <div className="absolute inset-0 z-30 flex items-center justify-center bg-kumo-base p-6">
      <div className="w-full max-w-sm sm:w-auto">{children}</div>
    </div>
  );
}
