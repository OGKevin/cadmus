"use client";

import { DropdownMenu } from "@cloudflare/kumo/components/dropdown";
import { Toolbar } from "@cloudflare/kumo/components/toolbar";
import { Tooltip } from "@cloudflare/kumo/components/tooltip";
import {
  ArrowLineDownIcon,
  ArrowLineUpIcon,
  CheckSquareIcon,
  ColumnsIcon,
  type Icon,
  TextAlignLeftIcon,
} from "@phosphor-icons/react";
import { useTranslations } from "next-intl";
import type { FieldActions } from "./field-menu";

function ToolbarAction({
  label,
  icon,
  pressed,
  disabled,
  onClick,
}: {
  label: string;
  icon: Icon;
  pressed?: boolean;
  disabled?: boolean;
  onClick: () => void;
}) {
  return (
    <Tooltip
      content={label}
      render={
        <Toolbar.Button
          icon={icon}
          aria-label={label}
          aria-pressed={pressed}
          disabled={disabled}
          className={pressed ? "bg-kumo-tint" : undefined}
          onClick={onClick}
        />
      }
    />
  );
}

export function LogToolbar({
  fields,
  actions,
  wrap,
  onWrapChange,
  selecting,
  onToggleSelecting,
  onStart,
  onEnd,
  locked,
}: {
  fields: { key: string; lines: number }[];
  actions: FieldActions;
  wrap: boolean;
  onWrapChange: (wrap: boolean) => void;
  selecting: boolean;
  onToggleSelecting: () => void;
  onStart: () => void;
  onEnd: () => void;
  locked: boolean;
}) {
  const t = useTranslations("companion");
  const columnsLabel = t("logsColumns");
  const wrapLabel = t("logsWrap");
  const selectLabel = t("logsSelectLines");
  const startLabel = t("logsJumpStart");
  const endLabel = t("logsJumpEnd");
  const listed = new Set(fields.map((field) => field.key));
  const extra = actions.columns.filter((key) => !listed.has(key));
  const empty = fields.length === 0 && extra.length === 0;

  return (
    <Toolbar size="sm">
      <DropdownMenu>
        <DropdownMenu.Trigger
          render={
            <Toolbar.Button
              icon={ColumnsIcon}
              aria-label={columnsLabel}
              disabled={empty}
            />
          }
        />
        <DropdownMenu.Content className="max-h-80 overflow-y-auto">
          {fields.map((field) => (
            <DropdownMenu.CheckboxItem
              key={field.key}
              checked={actions.columns.includes(field.key)}
              onCheckedChange={() => actions.toggleColumn(field.key)}
            >
              {field.key} ({field.lines})
            </DropdownMenu.CheckboxItem>
          ))}
          {extra.map((key) => (
            <DropdownMenu.CheckboxItem
              key={key}
              checked={actions.columns.includes(key)}
              onCheckedChange={() => actions.toggleColumn(key)}
            >
              {key}
            </DropdownMenu.CheckboxItem>
          ))}
        </DropdownMenu.Content>
      </DropdownMenu>
      <ToolbarAction
        label={wrapLabel}
        icon={TextAlignLeftIcon}
        pressed={wrap}
        onClick={() => onWrapChange(!wrap)}
      />
      <Tooltip
        content={selectLabel}
        render={
          <Toolbar.Button
            icon={CheckSquareIcon}
            aria-label={selectLabel}
            aria-pressed={selecting}
            disabled={locked}
            className={selecting ? "bg-kumo-tint" : undefined}
            onClick={onToggleSelecting}
          >
            <span className="hidden @3xl:inline">{selectLabel}</span>
          </Toolbar.Button>
        }
      />
      <ToolbarAction
        label={startLabel}
        icon={ArrowLineUpIcon}
        disabled={locked}
        onClick={onStart}
      />
      <ToolbarAction
        label={endLabel}
        icon={ArrowLineDownIcon}
        disabled={locked}
        onClick={onEnd}
      />
    </Toolbar>
  );
}
