"use client";

import { useTranslations } from "next-intl";
import { AutoSaveInput } from "@/components/auto-save-input";
import { MapPickerLeaflet } from "@/components/map-picker-leaflet";
import type { Coordinates } from "@/lib/companion";

function formatCoordinates(value: Coordinates | undefined): string {
  return value
    ? `${value.latitude.toFixed(4)}, ${value.longitude.toFixed(4)}`
    : "";
}

function parseCoordinates(text: string): Coordinates | null | undefined {
  const trimmed = text.trim();
  if (trimmed === "") return null;
  const parts = trimmed.split(",").map((part) => part.trim());
  if (parts.length !== 2 || parts.some((part) => part === "")) return undefined;
  const latitude = Number(parts[0]);
  const longitude = Number(parts[1]);
  if (
    !Number.isFinite(latitude) ||
    !Number.isFinite(longitude) ||
    Math.abs(latitude) > 90 ||
    Math.abs(longitude) > 180
  ) {
    return undefined;
  }
  return { latitude, longitude };
}

export function CoordinatesField({
  label,
  value,
  disabled,
  onUpdate,
}: {
  label: string;
  value: Coordinates | undefined;
  disabled: boolean;
  onUpdate: (value: Coordinates | null) => void;
}) {
  const t = useTranslations("companion");
  const text = formatCoordinates(value);
  const update = (next: string) => {
    const parsed = parseCoordinates(next);
    if (parsed !== undefined) onUpdate(parsed);
  };
  return (
    <div className="flex w-full items-center gap-2 sm:w-auto">
      <AutoSaveInput
        label={label}
        mode="coordinates"
        disabled={disabled}
        savedLabel={t("saved")}
        value={text}
        onUpdate={update}
      />
      <MapPickerLeaflet disabled={disabled} value={text} onPick={update} />
    </div>
  );
}
