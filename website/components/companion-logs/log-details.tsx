"use client";

import { Badge } from "@/components/badge";
import { Button } from "@cloudflare/kumo/components/button";
import { Text } from "@cloudflare/kumo/components/text";
import { CodeHighlighted } from "@cloudflare/kumo/code";
import { ColumnsIcon, MinusIcon, PlusIcon } from "@phosphor-icons/react";
import { useTranslations } from "next-intl";
import { useState } from "react";
import type { LogLine } from "@/lib/companion";
import {
  type JsonRow,
  copyText,
  formatBytes,
  prettyLogLine,
} from "@/lib/companion-logs";
import type { FilterAction } from "@/lib/log-filter";
import { FieldMenu, type RowActions, TargetMenu } from "./field-menu";
import { Highlight } from "./highlight";
import { useCopied } from "./use-copied";
import { SHORT_VALUE_CHARS, useFilterLabel } from "./use-filter-label";

export function LogDetails({
  line,
  row,
  actions,
  searchText,
}: {
  line: LogLine;
  row: JsonRow | null;
  actions: RowActions;
  searchText: string;
}) {
  const t = useTranslations("companion");
  const label = useFilterLabel();
  const [didCopy, setDidCopy] = useCopied<true>();
  const [json, setJson] = useState(false);
  const target = row?.target ?? "";

  async function onCopy() {
    if (await copyText(line.text)) setDidCopy(true);
  }

  const targetOnly: FilterAction = {
    kind: "target",
    target,
    hidden: false,
  };
  const targetHide: FilterAction = {
    kind: "target",
    target,
    hidden: true,
  };

  return (
    <div className="grid gap-1.5 whitespace-normal">
      <div className="flex items-start gap-2">
        <span className="min-w-0 flex-1 whitespace-pre-wrap break-words">
          <Text variant="mono">
            <Highlight
              value={row ? row.message : line.text}
              text={searchText}
            />
          </Text>
        </span>
        {row ? (
          <Button
            type="button"
            size="xs"
            variant="ghost"
            onClick={() => setJson(!json)}
          >
            {json ? t("logsFields") : t("logsJson")}
          </Button>
        ) : null}
        <Button
          type="button"
          size="xs"
          variant="ghost"
          onClick={() => void onCopy()}
        >
          {didCopy !== null ? t("logsCopied") : t("logsCopy")}
        </Button>
        {line.cutFrom > 0 ? (
          <Badge>{t("logsLineCut", { size: formatBytes(line.cutFrom) })}</Badge>
        ) : null}
      </div>
      {row ? (
        json ? (
          <CodeHighlighted
            code={prettyLogLine(line.text)}
            lang="json"
            variant="plain"
            className="[&_pre]:!whitespace-pre-wrap [&_pre]:!break-all"
          />
        ) : (
          <div className="grid grid-cols-[auto_auto_minmax(0,1fr)] gap-x-2">
            {row.timestamp ? (
              <>
                <span />
                <Text variant="mono-secondary">{t("logsDatetimeUtc")}</Text>
                <Text variant="mono">{row.timestamp}</Text>
              </>
            ) : null}
            {target ? (
              <>
                <span className="flex @max-3xl:gap-2">
                  <Button
                    size="xs"
                    variant="ghost"
                    shape="square"
                    title={t("logsOnly", {
                      filter: label(targetOnly, SHORT_VALUE_CHARS),
                    })}
                    icon={PlusIcon}
                    onClick={() => actions.applyFilter(targetOnly)}
                  />
                  <Button
                    size="xs"
                    variant="ghost"
                    shape="square"
                    title={t("logsHide", {
                      filter: label(targetOnly, SHORT_VALUE_CHARS),
                    })}
                    icon={MinusIcon}
                    onClick={() => actions.applyFilter(targetHide)}
                  />
                </span>
                <TargetMenu
                  target={target}
                  actions={actions}
                  className="text-kumo-subtle"
                >
                  {t("logsHeadTarget")}
                </TargetMenu>
                <span className="whitespace-pre-wrap break-all">
                  <Text variant="mono">{target}</Text>
                </span>
              </>
            ) : null}
            {row.fields.map((field) => {
              const only: FilterAction = {
                kind: "field",
                filter: { key: field.key, match: "is", value: field.value },
              };
              const hide: FilterAction = {
                kind: "field",
                filter: { key: field.key, match: "isNot", value: field.value },
              };
              const filterLabel = label(only, SHORT_VALUE_CHARS);
              return (
                <div
                  key={field.key}
                  className="col-span-3 grid grid-cols-subgrid items-center"
                >
                  <span className="flex @max-3xl:gap-2">
                    <Button
                      size="xs"
                      variant="ghost"
                      shape="square"
                      title={t("logsOnly", { filter: filterLabel })}
                      icon={PlusIcon}
                      onClick={() => actions.applyFilter(only)}
                    />
                    <Button
                      size="xs"
                      variant="ghost"
                      shape="square"
                      title={t("logsHide", { filter: filterLabel })}
                      icon={MinusIcon}
                      onClick={() => actions.applyFilter(hide)}
                    />
                    <Button
                      size="xs"
                      variant="ghost"
                      shape="square"
                      title={t("logsColumn", { name: field.key })}
                      icon={ColumnsIcon}
                      aria-pressed={actions.columns.includes(field.key)}
                      className={
                        actions.columns.includes(field.key)
                          ? "bg-kumo-tint"
                          : undefined
                      }
                      onClick={() => actions.toggleColumn(field.key)}
                    />
                  </span>
                  <FieldMenu
                    field={field}
                    actions={actions}
                    className="text-kumo-subtle"
                  >
                    {field.key}
                  </FieldMenu>
                  <span className="whitespace-pre-wrap break-all">
                    <Text variant="mono">
                      <Highlight value={field.value} text={searchText} />
                    </Text>
                  </span>
                </div>
              );
            })}
          </div>
        )
      ) : null}
    </div>
  );
}
