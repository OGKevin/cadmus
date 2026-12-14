import { allowPin, markPinRejected } from "./companion";
import { TOKEN_KEY } from "./companion-token";

const tokenListeners = new Set<() => void>();
let heldToken: string | null = null;

export function subscribeToken(listener: () => void) {
  tokenListeners.add(listener);
  return () => {
    tokenListeners.delete(listener);
  };
}

function readStoredToken() {
  try {
    return window.localStorage.getItem(TOKEN_KEY)?.trim() ?? "";
  } catch {
    return "";
  }
}

/**
 * The PIN this tab holds. It stays held after the device refuses it, even when
 * the stored copy is forgotten, so the page keeps its views mounted.
 */
export function currentHeldToken(): string {
  if (heldToken === null) heldToken = readStoredToken();
  return heldToken;
}

export function holdToken(next: string) {
  heldToken = next;
  for (const listener of tokenListeners) listener();
}

/** Removes the stored PIN only while it still equals `pin`, so a newer PIN from another tab survives. */
export function forgetStoredPin(pin: string) {
  try {
    if (window.localStorage.getItem(TOKEN_KEY)?.trim() === pin) {
      window.localStorage.removeItem(TOKEN_KEY);
    }
  } catch {
    return;
  }
}

/** Writes the PIN to storage; when storage refuses (quota, private mode) the PIN stays held in memory. */
function writeStoredPin(next: string) {
  try {
    window.localStorage.setItem(TOKEN_KEY, next);
  } catch {
    return;
  }
}

export function remember(next: string) {
  writeStoredPin(next);
  holdToken(next);
}

/**
 * Adopts a PIN stored by another tab. A removal means the PIN named by
 * `removed` was refused there, so it is rejected locally only when this tab
 * still holds that PIN; a new PIN is allowed and held, which makes the
 * connection hook check it once.
 */
export function adoptStoredToken(next: string, removed: string) {
  if (next === "") {
    const held = currentHeldToken();
    if (held && removed === held) markPinRejected(held);
    return;
  }
  if (next === currentHeldToken()) return;
  allowPin(next);
  holdToken(next);
}
