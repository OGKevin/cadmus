import { useEffect, useState } from "react";

/**
 * How long a copy confirmation stays on screen.
 */
const COPIED_RESET_MS = 2000;

/**
 * Holds the result of a copy and clears it after a short confirmation time.
 * `null` means nothing to confirm.
 */
export function useCopied<T>() {
  const [copied, setCopied] = useState<T | null>(null);

  useEffect(() => {
    if (copied === null) return;
    const timer = window.setTimeout(() => setCopied(null), COPIED_RESET_MS);
    return () => window.clearTimeout(timer);
  }, [copied]);

  return [copied, setCopied] as const;
}
