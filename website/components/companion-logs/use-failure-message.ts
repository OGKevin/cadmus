import { useCallback } from "react";
import { classifyCompanionFailure } from "@/lib/companion";

/**
 * Turns a failed companion request into the message to show. An unauthorized
 * failure reports the rejected token and shows no message.
 */
export function useFailureMessage(onTokenRejected?: () => void) {
  return useCallback(
    (error: unknown): string => {
      const failure = classifyCompanionFailure(error);
      if (failure.kind === "unauthorized") {
        onTokenRejected?.();
        return "";
      }
      return failure.message;
    },
    [onTokenRejected],
  );
}
