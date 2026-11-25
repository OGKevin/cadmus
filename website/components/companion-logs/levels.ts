import type { LogSeverity } from "@/lib/companion";

/**
 * Level colours for rows and pressed filter buttons. The tokens pair a dark
 * shade for the light theme with a light shade for the dark theme.
 */
export const LEVEL_TEXT: Record<string, string> = {
  trace: "text-kumo-subtle",
  debug: "text-kumo-info",
  info: "text-kumo-success",
  warn: "text-kumo-warning",
  error: "text-kumo-danger",
};

export const LEVEL_PRESSED: Record<LogSeverity, string> = {
  trace: "bg-kumo-tint ring ring-kumo-line",
  debug: "bg-kumo-info-tint ring ring-kumo-info/40",
  info: "bg-kumo-success-tint ring ring-kumo-success/40",
  warn: "bg-kumo-warning-tint ring ring-kumo-warning/40",
  error: "bg-kumo-danger-tint ring ring-kumo-danger/40",
};

/** Colours for the highlighted JSON tokens of an expanded entry. */
export const JSON_TOKEN_TEXT: Record<string, string> = {
  key: "text-kumo-info",
  string: "text-kumo-success",
  number: "text-kumo-warning",
  literal: "text-kumo-danger",
};
