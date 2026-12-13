import { useCallback, useEffect, useRef, useState } from "react";

/**
 * How long a copy confirmation stays on screen.
 */
const COPIED_RESET_MS = 2000;

/**
 * Holds the result of a copy and clears it after a short confirmation time.
 * `null` means nothing to confirm. Every call records a new event and starts
 * the timer over, even when the value is the same as the previous copy.
 */
export function useCopied<T>() {
  const [copied, setCopied] = useState<{ value: T; event: number } | null>(
    null,
  );
  const event = useRef(0);

  useEffect(() => {
    if (copied === null) return;
    const timer = window.setTimeout(() => setCopied(null), COPIED_RESET_MS);
    return () => window.clearTimeout(timer);
  }, [copied]);

  const copy = useCallback((value: T | null) => {
    if (value === null) {
      setCopied(null);
      return;
    }
    event.current += 1;
    setCopied({ value, event: event.current });
  }, []);

  return [copied === null ? null : copied.value, copy] as const;
}
