"use client";

import { useEffect, useRef, useState } from "react";
import { SAVE_DELAY_MS } from "@/components/auto-save-input";

export function FillColorControl({
  label,
  value,
  disabled,
  onUpdate,
}: {
  label: string;
  value: string;
  disabled: boolean;
  onUpdate: (value: string) => void;
}) {
  const [draft, setDraft] = useState(value);
  const [seen, setSeen] = useState(value);
  if (seen !== value) {
    setSeen(value);
    setDraft(value);
  }
  const onUpdateRef = useRef(onUpdate);

  useEffect(() => {
    onUpdateRef.current = onUpdate;
  });

  useEffect(() => {
    if (disabled || draft === value) return;
    const timer = window.setTimeout(
      () => onUpdateRef.current(draft),
      SAVE_DELAY_MS,
    );
    return () => window.clearTimeout(timer);
  }, [draft, value, disabled]);

  return (
    <input
      aria-label={label}
      className="h-9 w-16 cursor-pointer rounded-md border border-kumo-line bg-transparent disabled:cursor-not-allowed disabled:opacity-50"
      disabled={disabled}
      type="color"
      value={draft}
      onChange={(event) => setDraft(event.target.value)}
    />
  );
}
