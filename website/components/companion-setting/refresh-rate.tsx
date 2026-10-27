"use client";

import { useEffect, useRef, useState } from "react";
import { Button } from "@cloudflare/kumo/components/button";
import { Select } from "@cloudflare/kumo/components/select";
import { Text } from "@cloudflare/kumo/components/text";
import { useTranslations } from "next-intl";
import { SAVE_DELAY_MS } from "@/components/auto-save-input";
import { Panel } from "@/components/panel";
import { SavedInput } from "@/components/saved-input";
import type { RefreshRateValue, Setting } from "@/lib/companion";
import {
  blockDisallowedBeforeInput,
  blockDisallowedKey,
  blockDisallowedPaste,
  rateAllowed,
} from "@/lib/input-mask";

function refreshKey(value: RefreshRateValue) {
  return JSON.stringify({
    regular: value.regular,
    inverted: value.inverted,
    byKind: value.byKind,
  });
}

function extensionLabel(extension: string) {
  return extension.replace(/^EXTENSION_/, "").toUpperCase();
}

export function RefreshRateSetting({
  setting,
  pending,
  savedTick,
  onUpdate,
}: {
  setting: Extract<Setting, { kind: "refreshRate" }>;
  pending: boolean;
  savedTick?: number;
  onUpdate: (value: RefreshRateValue) => void;
}) {
  const t = useTranslations("companion");
  const value = setting.refreshRate;
  const [draft, setDraft] = useState(value);
  const [seen, setSeen] = useState({ key: refreshKey(value), pending });
  const key = refreshKey(value);
  if (seen.key !== key || seen.pending !== pending) {
    setSeen({ key, pending });
    if (seen.key !== key || (seen.pending && !pending)) setDraft(value);
  }
  const [localTick, setLocalTick] = useState(0);
  const onUpdateRef = useRef(onUpdate);
  const valueKey = useRef(refreshKey(value));
  const controlled = useRef(savedTick !== undefined);
  const tick = savedTick ?? localTick;
  const [edited, setEdited] = useState<string>();
  const [mark, setMark] = useState({ tick, field: edited });
  if (mark.tick !== tick) setMark({ tick, field: edited });
  const tickFor = (field: string) => (mark.field === field ? tick : 0);
  const disabled = pending;

  useEffect(() => {
    onUpdateRef.current = onUpdate;
  }, [onUpdate]);

  useEffect(() => {
    valueKey.current = refreshKey(value);
    controlled.current = savedTick !== undefined;
  }, [savedTick, value]);

  useEffect(() => {
    if (disabled || refreshKey(draft) === valueKey.current) return;
    const timer = window.setTimeout(() => {
      if (refreshKey(draft) === valueKey.current) return;
      onUpdateRef.current(draft);
      if (!controlled.current) setLocalTick((next) => next + 1);
    }, SAVE_DELAY_MS);
    return () => window.clearTimeout(timer);
  }, [draft, disabled]);

  function addFileType(extension: string) {
    setEdited(`${extension}:regular`);
    setDraft((current) => ({
      ...current,
      byKind: [
        ...current.byKind,
        {
          extension,
          regular: current.regular,
          inverted: current.inverted,
        },
      ],
      available: current.available.filter((item) => item !== extension),
    }));
  }

  function removeFileType(extension: string) {
    setEdited(undefined);
    setDraft((current) => ({
      ...current,
      byKind: current.byKind.filter((item) => item.extension !== extension),
      available: [...current.available, extension].sort(),
    }));
  }

  return (
    <Panel className="flex flex-col gap-4">
      <Text aria-hidden as="span">
        {setting.label}
      </Text>
      <div className="grid gap-3 sm:grid-cols-2">
        <RateField
          disabled={disabled}
          label={t("regular")}
          savedLabel={t("saved")}
          tick={tickFor("regular")}
          value={draft.regular}
          onChange={(regular) => {
            setEdited("regular");
            setDraft((current) => ({ ...current, regular }));
          }}
        />
        <RateField
          disabled={disabled}
          label={t("inverted")}
          savedLabel={t("saved")}
          tick={tickFor("inverted")}
          value={draft.inverted}
          onChange={(inverted) => {
            setEdited("inverted");
            setDraft((current) => ({ ...current, inverted }));
          }}
        />
      </div>
      <Text variant="secondary" size="sm">
        {t("refreshHint")}
      </Text>
      {draft.byKind.map((entry) => (
        <div
          key={entry.extension}
          className="grid items-end gap-3 border-t border-kumo-line pt-3 sm:grid-cols-[6rem_1fr_1fr_auto]"
        >
          <Text>{extensionLabel(entry.extension)}</Text>
          <RateField
            ariaLabel={`${extensionLabel(entry.extension)} ${t("regular")}`}
            disabled={disabled}
            label={t("regular")}
            savedLabel={t("saved")}
            tick={tickFor(`${entry.extension}:regular`)}
            value={entry.regular}
            onChange={(regular) => {
              setEdited(`${entry.extension}:regular`);
              setDraft((current) => ({
                ...current,
                byKind: current.byKind.map((item) =>
                  item.extension === entry.extension
                    ? { ...item, regular }
                    : item,
                ),
              }));
            }}
          />
          <RateField
            ariaLabel={`${extensionLabel(entry.extension)} ${t("inverted")}`}
            disabled={disabled}
            label={t("inverted")}
            savedLabel={t("saved")}
            tick={tickFor(`${entry.extension}:inverted`)}
            value={entry.inverted}
            onChange={(inverted) => {
              setEdited(`${entry.extension}:inverted`);
              setDraft((current) => ({
                ...current,
                byKind: current.byKind.map((item) =>
                  item.extension === entry.extension
                    ? { ...item, inverted }
                    : item,
                ),
              }));
            }}
          />
          <Button
            disabled={disabled}
            size="sm"
            type="button"
            variant="secondary-destructive"
            onClick={() => removeFileType(entry.extension)}
          >
            {t("remove")}
          </Button>
        </div>
      ))}
      {draft.available.length > 0 ? (
        <Select
          key={draft.available.join("\n")}
          aria-label={t("addFileType")}
          disabled={disabled}
          placeholder={t("addFileType")}
          onValueChange={(next) => {
            if (typeof next === "string" && next) addFileType(next);
          }}
        >
          {[...draft.available].sort().map((extension) => (
            <Select.Option key={extension} value={extension}>
              {extensionLabel(extension)}
            </Select.Option>
          ))}
        </Select>
      ) : null}
    </Panel>
  );
}

function RateField({
  label,
  value,
  disabled,
  savedLabel,
  tick,
  onChange,
  ariaLabel = label,
}: {
  label: string;
  value: number;
  disabled: boolean;
  savedLabel: string;
  tick: number;
  onChange: (value: number) => void;
  ariaLabel?: string;
}) {
  return (
    <label className="flex min-w-0 flex-col gap-1">
      <Text variant="secondary" size="sm">
        {label}
      </Text>
      <SavedInput
        aria-label={ariaLabel}
        className="w-full"
        disabled={disabled}
        inputMode="numeric"
        passwordManagerIgnore
        savedLabel={savedLabel}
        tick={tick}
        value={String(value)}
        onBeforeInput={(event) =>
          blockDisallowedBeforeInput(event, rateAllowed)
        }
        onChange={(event) => {
          const next = event.target.value;
          if (next === "") {
            onChange(0);
            return;
          }
          if (!rateAllowed(next)) {
            event.currentTarget.value = String(value);
            return;
          }
          onChange(Number(next));
        }}
        onKeyDown={(event) => blockDisallowedKey(event, rateAllowed)}
        onPaste={(event) => blockDisallowedPaste(event, rateAllowed)}
      />
    </label>
  );
}
