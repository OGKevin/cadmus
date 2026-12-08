"use client";

import type { ReactNode } from "react";
import { Label } from "@cloudflare/kumo/components/label";
import { Text } from "@cloudflare/kumo/components/text";
import { Panel } from "@/components/panel";

/**
 * One labelled setting row: the label (with optional help tooltip) on the left
 * and the control on the right, stacking on narrow screens.
 */
export function SettingRow({
  label,
  help,
  children,
}: {
  label: string;
  help?: ReactNode;
  children: ReactNode;
}) {
  return (
    <Panel className="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
      {help ? (
        <Label tooltip={help}>{label}</Label>
      ) : (
        <Text aria-hidden as="span">
          {label}
        </Text>
      )}
      <div className="flex w-full items-center gap-2 sm:w-auto">{children}</div>
    </Panel>
  );
}
