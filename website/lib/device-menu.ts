import { probeDevice } from "./companion";

export type DeviceMenuCheck = (signal: AbortSignal) => Promise<boolean>;

const DEVICE_MENU_TIMEOUT_MS = 3000;

const STORAGE_KEY = "cadmus.servedByDevice";

function readStoredAnswer(): boolean | null {
  try {
    if (typeof sessionStorage === "undefined") return null;
    const value = sessionStorage.getItem(STORAGE_KEY);
    if (value === "1") return true;
    if (value === "0") return false;
  } catch {
    return null;
  }
  return null;
}

function storeAnswer(served: boolean): void {
  try {
    if (typeof sessionStorage !== "undefined") {
      sessionStorage.setItem(STORAGE_KEY, served ? "1" : "0");
    }
  } catch {
    return;
  }
}

function runCheck(
  check: DeviceMenuCheck,
  timeoutMs: number,
): Promise<boolean | null> {
  const controller = new AbortController();
  const timeout = Promise.withResolvers<null>();
  const timer = setTimeout(() => {
    controller.abort();
    timeout.resolve(null);
  }, timeoutMs);
  const result = Promise.resolve()
    .then(() => check(controller.signal))
    .then(
      (served) => served === true,
      () => null,
    );
  return Promise.race([result, timeout.promise]).finally(() => {
    clearTimeout(timer);
  });
}

/** Runs an injected check at most once, without the tab's stored answer. */
export function createOneShotDeviceCheck(
  check: DeviceMenuCheck,
): () => Promise<boolean> {
  let outcome: Promise<boolean> | null = null;
  return () => {
    outcome ??= runCheck(check, DEVICE_MENU_TIMEOUT_MS).then(
      (served) => served ?? false,
    );
    return outcome;
  };
}

/**
 * Builds one page load's shared menu check. The first call reads the tab's
 * stored answer if there is one; otherwise it probes the origin, stores a
 * definite answer for the tab, and caches the result for this page load.
 */
export function createDeviceMenuCheck(
  timeoutMs = DEVICE_MENU_TIMEOUT_MS,
): () => Promise<boolean> {
  let outcome: Promise<boolean> | null = null;
  return () => {
    outcome ??= (async () => {
      const stored = readStoredAnswer();
      if (stored !== null) return stored;
      const served = await runCheck(probeDevice, timeoutMs);
      if (served === null) return false;
      storeAnswer(served);
      return served;
    })();
    return outcome;
  };
}

const sharedCheck = createDeviceMenuCheck();

export function checkDeviceForMenu(): Promise<boolean> {
  return sharedCheck();
}
