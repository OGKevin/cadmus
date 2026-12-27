"use client";

import type { ReactNode } from "react";

const MARK_CLASS = "rounded-sm bg-kumo-warning/30 text-inherit";

export function Highlight({ value, text }: { value: string; text: string }) {
  if (text.trim() === "") return value;
  const lowerValue = value.toLowerCase();
  const lowerText = text.toLowerCase();
  if (lowerValue.length !== value.length || lowerText.length !== text.length) {
    return value;
  }
  const first = lowerValue.indexOf(lowerText);
  if (first < 0) return value;
  const parts: ReactNode[] = [];
  let from = 0;
  let at = first;
  while (at >= 0) {
    if (at > from) parts.push(value.slice(from, at));
    parts.push(
      <mark key={at} className={MARK_CLASS}>
        {value.slice(at, at + lowerText.length)}
      </mark>,
    );
    from = at + lowerText.length;
    at = lowerValue.indexOf(lowerText, from);
  }
  if (from < value.length) parts.push(value.slice(from));
  return <>{parts}</>;
}
