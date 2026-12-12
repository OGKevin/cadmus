"use client";

import { useEffect, useRef, useState, type FormEvent } from "react";
import { SavedInput } from "@/components/saved-input";
import {
  blockDisallowedBeforeInput,
  blockDisallowedKey,
  blockDisallowedPaste,
  draftAllowed,
  draftReady,
  fieldMode,
  type TextMode,
} from "@/lib/input-mask";

export const SAVE_DELAY_MS = 500;

export function AutoSaveInput({
  label,
  mode,
  disabled = false,
  savedLabel,
  savedTick,
  value,
  onUpdate,
}: {
  label: string;
  mode: TextMode;
  disabled?: boolean;
  savedLabel: string;
  savedTick?: number;
  value: string;
  onUpdate: (value: string) => void;
}) {
  const [draft, setDraft] = useState(value);
  const [seen, setSeen] = useState({ value, disabled });
  if (seen.value !== value || seen.disabled !== disabled) {
    setSeen({ value, disabled });
    if (seen.value !== value || (seen.disabled && !disabled)) setDraft(value);
  }
  const [localTick, setLocalTick] = useState(0);
  const timerRef = useRef<number | null>(null);
  const onUpdateRef = useRef(onUpdate);
  const valueRef = useRef(value);
  const controlled = useRef(savedTick !== undefined);
  const tick = savedTick ?? localTick;

  useEffect(() => {
    onUpdateRef.current = onUpdate;
  }, [onUpdate]);

  useEffect(() => {
    valueRef.current = value;
    controlled.current = savedTick !== undefined;
  }, [savedTick, value]);

  useEffect(() => {
    if (disabled || !draftReady(mode, draft) || draft === valueRef.current) {
      return;
    }
    const timer = window.setTimeout(() => {
      timerRef.current = null;
      if (!draftReady(mode, draft) || draft === valueRef.current) return;
      onUpdateRef.current(draft);
      if (!controlled.current) setLocalTick((next) => next + 1);
    }, SAVE_DELAY_MS);
    timerRef.current = timer;
    return () => {
      window.clearTimeout(timer);
      if (timerRef.current === timer) timerRef.current = null;
    };
  }, [draft, mode, disabled]);

  return (
    <SavedInput
      aria-label={label}
      autoComplete="off"
      className="w-full sm:w-64"
      disabled={disabled}
      inputMode={fieldMode(mode)}
      passwordManagerIgnore
      savedLabel={savedLabel}
      tick={tick}
      value={draft}
      onBeforeInput={(event: FormEvent<HTMLInputElement>) => {
        if (mode !== "text")
          blockDisallowedBeforeInput(event, (next) => draftAllowed(mode, next));
      }}
      onBlur={() => {
        if (!draftReady(mode, draft)) {
          setDraft(valueRef.current);
          return;
        }
        if (draft === valueRef.current) return;
        if (timerRef.current !== null) {
          window.clearTimeout(timerRef.current);
          timerRef.current = null;
        }
        onUpdateRef.current(draft);
        if (!controlled.current) setLocalTick((next) => next + 1);
      }}
      onChange={(event) => {
        const next = event.target.value;
        if (!draftAllowed(mode, next)) {
          event.currentTarget.value = draft;
          return;
        }
        setDraft(next);
      }}
      onKeyDown={(event) => {
        if (mode !== "text") {
          blockDisallowedKey(event, (next) => draftAllowed(mode, next));
        }
      }}
      onPaste={(event) => {
        if (mode !== "text")
          blockDisallowedPaste(event, (next) => draftAllowed(mode, next));
      }}
    />
  );
}
