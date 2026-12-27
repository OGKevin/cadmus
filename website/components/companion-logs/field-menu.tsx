"use client";

import { cn } from "@cloudflare/kumo";
import { Button } from "@cloudflare/kumo/components/button";
import { DropdownMenu } from "@cloudflare/kumo/components/dropdown";
import {
  ColumnsIcon,
  CopyIcon,
  FunnelIcon,
  type Icon,
  MinusIcon,
  PlusIcon,
} from "@phosphor-icons/react";
import { useTranslations } from "next-intl";
import type { ReactNode } from "react";
import { copyText, type LogField } from "@/lib/companion-logs";
import type { FilterAction } from "@/lib/log-filter";
import { SHORT_VALUE_CHARS, useFilterLabel } from "./use-filter-label";

export type FieldActions = {
  columns: string[];
  toggleColumn: (key: string) => void;
};

export type RowActions = FieldActions & {
  applyFilter: (action: FilterAction) => void;
};

type MenuItem = {
  icon: Icon;
  label: string;
  onClick: () => void;
};

function LogMenu({
  items,
  children,
  className,
}: {
  items: MenuItem[];
  children: ReactNode;
  className?: string;
}) {
  return (
    <DropdownMenu>
      <DropdownMenu.Trigger
        render={
          <Button
            type="button"
            size="xs"
            variant="ghost"
            className={cn(
              "-mx-1 max-w-full justify-start px-1 font-mono text-sm font-normal",
              className,
            )}
          >
            <span className="truncate">{children}</span>
          </Button>
        }
      />
      <DropdownMenu.Content align="start">
        {items.map((item) => (
          <DropdownMenu.Item
            key={item.label}
            icon={item.icon}
            onClick={item.onClick}
          >
            {item.label}
          </DropdownMenu.Item>
        ))}
      </DropdownMenu.Content>
    </DropdownMenu>
  );
}

export function FieldMenu({
  field: { key, value },
  actions,
  children,
  className,
}: {
  field: LogField;
  actions: RowActions;
  className?: string;
  children: ReactNode;
}) {
  const t = useTranslations("companion");
  const label = useFilterLabel();
  const only: FilterAction = {
    kind: "field",
    filter: { key, match: "is", value },
  };
  const hide: FilterAction = {
    kind: "field",
    filter: { key, match: "isNot", value },
  };
  const present: FilterAction = {
    kind: "field",
    filter: { key, match: "present", value: "" },
  };
  const filterLabel = label(only, SHORT_VALUE_CHARS);
  const items: MenuItem[] = [
    {
      icon: PlusIcon,
      label: t("logsOnly", { filter: filterLabel }),
      onClick: () => actions.applyFilter(only),
    },
    {
      icon: MinusIcon,
      label: t("logsHide", { filter: filterLabel }),
      onClick: () => actions.applyFilter(hide),
    },
    {
      icon: FunnelIcon,
      label: t("logsPresent", { name: key }),
      onClick: () => actions.applyFilter(present),
    },
    {
      icon: ColumnsIcon,
      label: actions.columns.includes(key)
        ? t("logsRemoveColumn")
        : t("logsAddColumn"),
      onClick: () => actions.toggleColumn(key),
    },
    {
      icon: CopyIcon,
      label: t("logsCopyValue"),
      onClick: () => void copyText(value),
    },
  ];

  return (
    <LogMenu items={items} className={className}>
      {children}
    </LogMenu>
  );
}

export function TargetMenu({
  target,
  actions,
  children,
  className,
}: {
  target: string;
  actions: RowActions;
  className?: string;
  children: ReactNode;
}) {
  const t = useTranslations("companion");
  const label = useFilterLabel();
  const only: FilterAction = { kind: "target", target, hidden: false };
  const hide: FilterAction = { kind: "target", target, hidden: true };
  const filterLabel = label(only, SHORT_VALUE_CHARS);
  const items: MenuItem[] = [
    {
      icon: PlusIcon,
      label: t("logsOnly", { filter: filterLabel }),
      onClick: () => actions.applyFilter(only),
    },
    {
      icon: MinusIcon,
      label: t("logsHide", { filter: filterLabel }),
      onClick: () => actions.applyFilter(hide),
    },
    {
      icon: CopyIcon,
      label: t("logsCopyValue"),
      onClick: () => void copyText(target),
    },
  ];

  return (
    <LogMenu items={items} className={className}>
      {children}
    </LogMenu>
  );
}
