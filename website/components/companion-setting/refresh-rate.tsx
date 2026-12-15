"use client";

import { useTranslations } from "next-intl";
import { Button } from "@cloudflare/kumo/components/button";
import { ChoiceSelect, type ChoiceOption } from "@/components/choice-select";
import { Panel } from "@/components/panel";
import {
  EXTENSIONS,
  type Extension,
  type RefreshRateOverride,
} from "@/lib/companion";
import { SettingRow } from "./index";
import { extensionLabel } from "./checks";
import { NumberField } from "./number";

export function RefreshRateOverrides({
  overrides,
  defaults,
  disabled,
  onSet,
  onRemove,
}: {
  overrides: RefreshRateOverride[];
  defaults: { regular: number; inverted: number };
  disabled: boolean;
  onSet: (override: RefreshRateOverride) => void;
  onRemove: (extension: Extension) => void;
}) {
  const t = useTranslations("companion");
  const taken = new Set(overrides.map((override) => override.extension));
  const addable: ChoiceOption<Extension>[] = EXTENSIONS.filter(
    (extension) => !taken.has(extension),
  ).map((extension) => ({ id: extension, label: extensionLabel(extension) }));

  return (
    <div className="flex flex-col gap-3">
      {overrides.map((override) => {
        const name = extensionLabel(override.extension);
        return (
          <Panel key={override.extension} className="flex flex-col gap-4">
            <SettingRow label={t("labels.extensionRegularRate", { name })}>
              <NumberField
                label={t("labels.extensionRegularRate", { name })}
                mode="rate"
                value={override.regular}
                disabled={disabled}
                onUpdate={(regular) => onSet({ ...override, regular })}
              />
            </SettingRow>
            <SettingRow label={t("labels.extensionInvertedRate", { name })}>
              <NumberField
                label={t("labels.extensionInvertedRate", { name })}
                mode="rate"
                value={override.inverted}
                disabled={disabled}
                onUpdate={(inverted) => onSet({ ...override, inverted })}
              />
            </SettingRow>
            <Button
              aria-label={t("removeRefreshRate", { name })}
              disabled={disabled}
              size="sm"
              type="button"
              variant="secondary-destructive"
              onClick={() => onRemove(override.extension)}
            >
              {t("remove")}
            </Button>
          </Panel>
        );
      })}
      {addable.length > 0 && (
        <SettingRow label={t("addFileType")}>
          <ChoiceSelect<Extension>
            label={t("addFileType")}
            value=""
            options={addable}
            disabled={disabled}
            placeholder={t("choose")}
            onUpdate={(extension) =>
              onSet({
                extension,
                regular: defaults.regular,
                inverted: defaults.inverted,
              })
            }
          />
        </SettingRow>
      )}
    </div>
  );
}
