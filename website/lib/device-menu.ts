import { isServedByDevice } from "./companion";

export type DeviceMenuCheck = (signal: AbortSignal) => Promise<boolean>;

export const DEVICE_MENU_TIMEOUT_MS = 3000;

export function runDeviceMenuCheck(
  check: DeviceMenuCheck = isServedByDevice,
  timeoutMs = DEVICE_MENU_TIMEOUT_MS,
): Promise<boolean> {
  const controller = new AbortController();
  const timeout = Promise.withResolvers<false>();
  const timer = setTimeout(() => {
    controller.abort();
    timeout.resolve(false);
  }, timeoutMs);
  const result = Promise.resolve()
    .then(() => check(controller.signal))
    .then(
      (served) => served === true,
      () => false,
    );
  return Promise.race([result, timeout.promise]).finally(() => {
    clearTimeout(timer);
  });
}

export function createOneShotDeviceCheck(
  check?: DeviceMenuCheck,
): () => Promise<boolean> {
  let outcome: Promise<boolean> | null = null;
  return () => {
    outcome ??= runDeviceMenuCheck(check);
    return outcome;
  };
}

const sharedCheck = createOneShotDeviceCheck();

export function checkDeviceForMenu(): Promise<boolean> {
  return sharedCheck();
}
