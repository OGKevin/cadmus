"use client";

import { Button } from "@cloudflare/kumo/components/button";
import { RowsIcon, SquaresFourIcon } from "@phosphor-icons/react";
import { useTranslations } from "next-intl";

export type Layout = "cards" | "compact";

export function LayoutToggle({
  layout,
  onChange,
}: {
  layout: Layout;
  onChange: (layout: Layout) => void;
}) {
  const t = useTranslations("companion.ota");
  return (
    <div
      aria-label={t("layout")}
      className="flex rounded-lg border border-kumo-line p-0.5"
      role="group"
    >
      <Button
        aria-label={t("compactRows")}
        aria-pressed={layout === "compact"}
        icon={RowsIcon}
        shape="square"
        size="sm"
        type="button"
        variant={layout === "compact" ? "secondary" : "ghost"}
        onClick={() => onChange("compact")}
      />
      <Button
        aria-label={t("cards")}
        aria-pressed={layout === "cards"}
        icon={SquaresFourIcon}
        shape="square"
        size="sm"
        type="button"
        variant={layout === "cards" ? "secondary" : "ghost"}
        onClick={() => onChange("cards")}
      />
    </div>
  );
}
