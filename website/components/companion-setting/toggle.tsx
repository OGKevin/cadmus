"use client";

import { Switch } from "@cloudflare/kumo/components/switch";
import { SettingRow } from "./index";

export function ToggleRow({
  label,
  checked,
  disabled,
  onUpdate,
}: {
  label: string;
  checked: boolean;
  disabled: boolean;
  onUpdate: (checked: boolean) => void;
}) {
  return (
    <SettingRow label={label}>
      <Switch
        aria-label={label}
        checked={checked}
        disabled={disabled}
        onCheckedChange={onUpdate}
      />
    </SettingRow>
  );
}
