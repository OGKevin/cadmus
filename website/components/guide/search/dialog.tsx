"use client";

import type { DefaultSearchDialogProps } from "fumadocs-ui/components/dialog/search-default";
import { useLocale } from "next-intl";
import { GuideSearch } from "./index";

/** Used by Fumadocs' collapsed-sidebar search button. */
export function GuideSearchDialog({
  open,
  onOpenChange,
}: DefaultSearchDialogProps) {
  const locale = useLocale();
  return (
    <GuideSearch
      locale={locale}
      open={open}
      onOpenChange={onOpenChange}
      hideTrigger
    />
  );
}
