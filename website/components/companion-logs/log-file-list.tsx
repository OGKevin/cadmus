"use client";

import { Badge } from "@/components/badge";
import { ScrollArea } from "@/components/scrollbar/scroll-area";
import type { LogFile } from "@/lib/companion";
import { formatBytes } from "@/lib/companion-logs";
import { Button } from "@cloudflare/kumo/components/button";
import { Table } from "@cloudflare/kumo/components/table";
import { Text } from "@cloudflare/kumo/components/text";
import { useTranslations } from "next-intl";
import { useRef } from "react";
import { clickedRow } from "./clicked-row";

export function LogFileList({
  logs,
  busy,
  selected,
  onToggle,
  onToggleAll,
  onOpen,
}: {
  logs: LogFile[];
  busy: boolean;
  selected: Set<string>;
  onToggle: (id: string) => void;
  onToggleAll: (selected: boolean) => void;
  onOpen: (log: LogFile) => void;
}) {
  const t = useTranslations("companion");
  const scrollRef = useRef<HTMLDivElement>(null);
  const listedSelected = logs.filter((log) => selected.has(log.id)).length;
  const allSelected = logs.length > 0 && listedSelected === logs.length;

  return (
    <ScrollArea scrollRef={scrollRef} aria-busy={busy} className="flex-1">
      <Table className="[&_td]:py-2">
        <Table.Header variant="compact" sticky>
          <Table.Row>
            <Table.CheckHead
              label={t("logsSelectAll")}
              checked={allSelected}
              indeterminate={listedSelected > 0 && !allSelected}
              disabled={busy}
              onCheckedChange={onToggleAll}
            />
            <Table.Head>{t("logsHeadStarted")}</Table.Head>
            <Table.Head>{t("logsHeadSize")}</Table.Head>
            <Table.Head className="@max-3xl:hidden">
              {t("logsHeadFile")}
            </Table.Head>
          </Table.Row>
        </Table.Header>
        <Table.Body>
          {logs.map((log) => (
            <Table.Row
              key={log.id}
              variant={selected.has(log.id) ? "selected" : "default"}
              className="cursor-pointer hover:bg-kumo-tint"
              onClick={(event) => {
                if (!busy && clickedRow(event)) onOpen(log);
              }}
            >
              <Table.CheckCell
                label={log.name}
                checked={selected.has(log.id)}
                disabled={busy}
                onCheckedChange={() => onToggle(log.id)}
              />
              <Table.Cell>
                <span className="flex items-center gap-2 whitespace-nowrap">
                  <Button
                    type="button"
                    size="sm"
                    variant="ghost"
                    disabled={busy}
                    aria-label={`${t("logsOpen")} ${log.name}`}
                    className="-mx-2 text-base font-normal"
                    onClick={() => onOpen(log)}
                  >
                    {log.kind === "launcher"
                      ? t("logsLauncherKind")
                      : log.started
                        ? new Date(log.started).toLocaleString()
                        : log.name}
                  </Button>
                  {log.current ? <Badge>{t("logsCurrent")}</Badge> : null}
                </span>
              </Table.Cell>
              <Table.Cell className="whitespace-nowrap text-kumo-subtle">
                {formatBytes(log.size)}
              </Table.Cell>
              <Table.Cell className="w-full @max-3xl:hidden">
                <Text variant="mono-secondary">{log.name}</Text>
              </Table.Cell>
            </Table.Row>
          ))}
        </Table.Body>
      </Table>
    </ScrollArea>
  );
}
