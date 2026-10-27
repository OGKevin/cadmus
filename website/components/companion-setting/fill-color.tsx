"use client";

import { useEffect, useRef, useState } from "react";
import { SAVE_DELAY_MS } from "@/components/auto-save-input";
import { ChoiceSelect } from "@/components/choice-select";
import { fillColorChoice, type SettingChoice } from "@/lib/companion";

function fillHex(choice: SettingChoice): string {
  return /^#[0-9a-fA-F]{6}$/.test(choice.selected)
    ? choice.selected.toLowerCase()
    : "#ffffff";
}

export function FillColorControl({
  label,
  choice,
  disabled,
  placeholder,
  rgbLabel,
  onUpdate,
}: {
  label: string;
  choice: SettingChoice;
  disabled: boolean;
  placeholder: string;
  rgbLabel: string;
  onUpdate: (value: string) => void;
}) {
  const trimmed = fillColorChoice(choice);
  const hex = fillHex(trimmed);
  const [draft, setDraft] = useState(hex);
  const [seen, setSeen] = useState({ hex, disabled });
  const onUpdateRef = useRef(onUpdate);
  if (seen.hex !== hex || seen.disabled !== disabled) {
    setSeen({ hex, disabled });
    if (seen.hex !== hex || (seen.disabled && !disabled)) setDraft(hex);
  }

  useEffect(() => {
    onUpdateRef.current = onUpdate;
  }, [onUpdate]);

  useEffect(() => {
    if (disabled || draft === hex) return;
    const timer = window.setTimeout(
      () => onUpdateRef.current(draft),
      SAVE_DELAY_MS,
    );
    return () => window.clearTimeout(timer);
  }, [draft, hex, disabled]);

  return (
    <div className="flex w-full items-center gap-2 sm:w-auto">
      <ChoiceSelect
        choice={trimmed}
        disabled={disabled}
        label={label}
        placeholder={placeholder}
        onUpdate={onUpdate}
      />
      <input
        aria-label={rgbLabel}
        className="h-10 w-12 shrink-0 cursor-pointer rounded-lg border border-kumo-line bg-kumo-base p-1"
        disabled={disabled}
        type="color"
        value={draft}
        onChange={(event) => setDraft(event.target.value)}
      />
    </div>
  );
}
