import type { ClipboardEvent, FormEvent, KeyboardEvent } from "react";

export type TextMode =
  | "text"
  | "integer"
  | "number"
  | "hostname"
  | "coordinates"
  | "rate";

export function draftAllowed(mode: TextMode, value: string) {
  if (mode === "integer") return /^\d*$/.test(value);
  if (mode === "rate") return rateAllowed(value);
  if (mode === "number") return /^-?\d*\.?\d*$/.test(value);
  if (mode === "hostname") return hostnameDraftAllowed(value);
  if (mode === "coordinates") return coordinateDraftAllowed(value);
  return true;
}

export function draftReady(mode: TextMode, value: string) {
  if (mode === "integer") return /^\d+$/.test(value);
  if (mode === "rate") return rateAllowed(value) && /^\d+$/.test(value);
  if (mode === "number") return /^-?(?:\d+(?:\.\d+)?|\.\d+)$/.test(value);
  if (mode === "hostname") return hostnameDraftReady(value);
  if (mode === "coordinates") return coordinateDraftReady(value);
  return true;
}

function hostnameDraftAllowed(value: string) {
  if (value === "") return true;
  if (value.length > 253) return false;
  if (value.startsWith("[")) return bracketDraft(value);
  if (value.includes(":")) {
    return ipv6Draft(value) || namePortDraft(value);
  }
  return hostnameLabelsAllowed(value, true);
}

function hostnameDraftReady(value: string) {
  const trimmed = value.trim();
  if (trimmed === "") return true;
  return isNetworkAddress(trimmed);
}

function isNetworkAddress(value: string) {
  const host = stripNtpPort(value);
  return isIpv4(host) || isIpv6(host) || isHostname(host);
}

function stripNtpPort(value: string) {
  const bracket = value.match(/^\[(.+)]:123$/);
  if (bracket) return bracket[1];
  const index = value.lastIndexOf(":");
  if (index === -1 || value.slice(index + 1) !== "123") return value;
  const host = value.slice(0, index);
  if (!host.includes(":") || isIpv4(host) || isIpv6(host)) return host;
  return value;
}

function isHostname(value: string) {
  // A single trailing dot is the fully qualified form of a DNS name, which the
  // device parser accepts; validate the labels without it.
  const name = value.endsWith(".") ? value.slice(0, -1) : value;
  if (name.length === 0 || name.length > 253) return false;
  if (name.startsWith(".")) return false;
  return hostnameLabelsAllowed(name, false);
}

function hostnameLabelsAllowed(value: string, prefix: boolean) {
  if (!/^[A-Za-z0-9.-]*$/.test(value)) return false;
  if (value.includes("..") || value.startsWith(".")) return false;
  const labels = value.split(".");
  return labels.every((label, index) => {
    const last = index === labels.length - 1;
    if (label === "") return prefix && last;
    if (label.length > 63 || label.startsWith("-")) return false;
    if (label.endsWith("-") && !(prefix && last)) return false;
    return /^[A-Za-z0-9-]+$/.test(label);
  });
}

function namePortDraft(value: string) {
  const index = value.lastIndexOf(":");
  if (index === -1) return hostnameLabelsAllowed(value, true);
  const name = value.slice(0, index);
  const port = value.slice(index + 1);
  if (name === "" || name.includes(":")) return false;
  if (!hostnameLabelsAllowed(name, false)) return false;
  return "123".startsWith(port);
}

function bracketDraft(value: string) {
  if (!value.startsWith("[") || value.indexOf("[", 1) !== -1) return false;
  const end = value.indexOf("]");
  if (end === -1) return ipv6Draft(value.slice(1));
  if (value.indexOf("]", end + 1) !== -1) return false;
  const inside = value.slice(1, end);
  if (inside === "" || !ipv6Draft(inside)) return false;
  const rest = value.slice(end + 1);
  if (rest === "") return true;
  if (!rest.startsWith(":")) return false;
  return "123".startsWith(rest.slice(1));
}

function ipv6Draft(value: string) {
  if (value === "") return true;
  if (value.includes(".") || value.includes(":::")) return false;
  if (!/^[0-9A-Fa-f:]+$/.test(value)) return false;
  if (value.split("::").length - 1 > 1) return false;
  const groups = value.split(":").filter((group) => group.length > 0);
  if (groups.some((group) => group.length > 4)) return false;
  const max = value.includes("::") ? 7 : 8;
  return groups.length <= max;
}

function isIpv4(value: string) {
  const parts = value.split(".");
  if (parts.length !== 4) return false;
  return parts.every((part) => {
    if (!/^\d{1,3}$/.test(part)) return false;
    if (part.length > 1 && part.startsWith("0")) return false;
    const octet = Number(part);
    return octet <= 255;
  });
}

function isIpv6(value: string) {
  if (!ipv6Draft(value) || value === "" || value.includes(".")) return false;
  if (value.startsWith(":") && !value.startsWith("::")) return false;
  if (value.endsWith(":") && !value.endsWith("::")) return false;
  const groups = value.split(":").filter((group) => group.length > 0);
  if (value.includes("::")) return groups.length <= 7;
  return groups.length === 8;
}

function coordinateDraftAllowed(value: string) {
  if (!/^\s*-?\d*\.?\d*(,\s*-?\d*\.?\d*)?\s*$/.test(value)) return false;
  const comma = value.indexOf(",");
  const latitude = (comma === -1 ? value : value.slice(0, comma)).trim();
  if (comma !== -1 && latitude === "") return false;
  if (!partialInRange(latitude, -90, 90)) return false;
  if (comma === -1) return true;
  return partialInRange(value.slice(comma + 1), -180, 180);
}

function coordinateDraftReady(value: string) {
  const trimmed = value.trim();
  if (trimmed === "") return true;
  const match = trimmed.match(/^(-?\d+(?:\.\d+)?)\s*,\s*(-?\d+(?:\.\d+)?)$/);
  if (!match) return false;
  const latitude = Number(match[1]);
  const longitude = Number(match[2]);
  return (
    latitude >= -90 && latitude <= 90 && longitude >= -180 && longitude <= 180
  );
}

function partialInRange(raw: string, min: number, max: number) {
  const text = raw.trim();
  if (text === "" || text === "-" || text === "." || text === "-.") return true;
  if (!/^-?\d*\.?\d*$/.test(text)) return false;
  const number = Number(text.endsWith(".") ? text.slice(0, -1) : text);
  return Number.isFinite(number) && number >= min && number <= max;
}

export function fieldMode(mode: TextMode) {
  if (mode === "integer" || mode === "rate") return "numeric" as const;
  if (mode === "number") return "decimal" as const;
  return "text" as const;
}

function inputAfterEdit(input: HTMLInputElement, insert: string) {
  const start = input.selectionStart ?? input.value.length;
  const end = input.selectionEnd ?? input.value.length;
  return input.value.slice(0, start) + insert + input.value.slice(end);
}

export function blockDisallowedKey(
  event: KeyboardEvent<HTMLInputElement>,
  allowed: (value: string) => boolean,
) {
  if (
    event.ctrlKey ||
    event.metaKey ||
    event.altKey ||
    event.key.length !== 1
  ) {
    return;
  }
  if (!allowed(inputAfterEdit(event.currentTarget, event.key))) {
    event.preventDefault();
  }
}

export function blockDisallowedBeforeInput(
  event: FormEvent<HTMLInputElement>,
  allowed: (value: string) => boolean,
) {
  const native = event.nativeEvent;
  if (!(native instanceof InputEvent)) return;
  if (
    native.inputType.startsWith("delete") ||
    native.inputType === "historyUndo" ||
    native.inputType === "historyRedo"
  ) {
    return;
  }
  if (!allowed(inputAfterEdit(event.currentTarget, native.data ?? ""))) {
    event.preventDefault();
  }
}

export function blockDisallowedPaste(
  event: ClipboardEvent<HTMLInputElement>,
  allowed: (value: string) => boolean,
) {
  const pasted = event.clipboardData.getData("text");
  if (!allowed(inputAfterEdit(event.currentTarget, pasted))) {
    event.preventDefault();
  }
}

export function rateAllowed(value: string) {
  if (value === "") return true;
  if (!/^\d+$/.test(value)) return false;
  return Number(value) <= 255;
}
