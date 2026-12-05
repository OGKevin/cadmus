"use client";

import { Switch } from "@cloudflare/kumo/components/switch";
import { useTranslations } from "next-intl";
import { AutoSaveInput } from "@/components/auto-save-input";
import { ChoiceSelect } from "@/components/choice-select";
import { MapPickerLeaflet } from "@/components/map-picker-leaflet";
import type { DirectoryListing, Setting, SettingInput } from "@/lib/companion";
import { FillColorControl } from "./fill-color";
import { ImageChoiceControl } from "./image-choice";

const INTERMISSION_IMAGE_IDS = new Set([
  "IntermissionSuspend",
  "IntermissionPowerOff",
  "IntermissionShare",
]);

export function SettingControl({
  setting,
  pending,
  savedTick,
  onGetFile,
  onListDirectory,
  onUpdate,
}: {
  setting: Setting;
  pending: boolean;
  savedTick?: number;
  onGetFile?: (path: string) => Promise<Blob>;
  onListDirectory?: (
    path: string,
    extensions?: string[],
  ) => Promise<DirectoryListing>;
  onUpdate: (value: SettingInput) => void;
}) {
  const t = useTranslations("companion");
  const disabled = pending;

  if (setting.kind === "toggle") {
    return (
      <Switch
        aria-label={setting.label}
        checked={setting.toggle}
        disabled={disabled}
        onCheckedChange={onUpdate}
      />
    );
  }

  if (setting.kind === "choice") {
    if (setting.id === "IntermissionFillColor") {
      return (
        <FillColorControl
          choice={setting.choice}
          disabled={disabled}
          label={setting.label}
          placeholder={t("choose")}
          rgbLabel={t("rgb")}
          onUpdate={onUpdate}
        />
      );
    }
    if (INTERMISSION_IMAGE_IDS.has(setting.id)) {
      return (
        <ImageChoiceControl
          choice={setting.choice}
          disabled={disabled}
          label={setting.label}
          onGetFile={onGetFile}
          onListDirectory={onListDirectory}
          onUpdate={onUpdate}
        />
      );
    }
    return (
      <ChoiceSelect
        choice={setting.choice}
        disabled={disabled}
        label={setting.label}
        placeholder={t("choose")}
        onUpdate={onUpdate}
      />
    );
  }

  if (setting.kind !== "text") return null;

  const input = (
    <AutoSaveInput
      label={setting.label}
      mode={setting.mode}
      savedLabel={t("saved")}
      savedTick={savedTick}
      value={setting.text}
      onUpdate={onUpdate}
    />
  );

  if (setting.mode !== "coordinates") return input;

  return (
    <div className="flex w-full items-center gap-2 sm:w-auto">
      {input}
      <MapPickerLeaflet
        disabled={disabled}
        value={setting.text}
        onPick={onUpdate}
      />
    </div>
  );
}
