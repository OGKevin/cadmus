"use client";

import { useTranslations } from "next-intl";
import { AutoSaveInput } from "@/components/auto-save-input";

function parseNumber(text: string): number | null {
  const trimmed = text.trim();
  if (trimmed === "") return null;
  const value = Number(trimmed);
  return Number.isFinite(value) ? value : null;
}

export function NumberField({
  label,
  mode,
  value,
  disabled,
  onUpdate,
}: {
  label: string;
  mode: "integer" | "number" | "rate";
  value: number;
  disabled: boolean;
  onUpdate: (value: number) => void;
}) {
  const t = useTranslations("companion");
  return (
    <AutoSaveInput
      label={label}
      mode={mode}
      disabled={disabled}
      savedLabel={t("saved")}
      value={String(value)}
      onUpdate={(text) => {
        const next = parseNumber(text);
        if (next !== null) onUpdate(next);
      }}
    />
  );
}
