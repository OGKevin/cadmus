"use client";

import { Text } from "@cloudflare/kumo/components/text";
import { useTranslations } from "next-intl";
import { formatBytes } from "@/lib/companion-logs";
import type { LogFile } from "@/lib/companion";
import { ScrollArea } from "@/components/scroll-area";

export function LogFileList({
  logs,
  busy,
  selected,
  onToggle,
  onOpen,
}: {
  logs: LogFile[];
  busy: boolean;
  selected: Set<string>;
  onToggle: (id: string) => void;
  onOpen: (log: LogFile) => void;
}) {
  const t = useTranslations("companion");
  return (
    <ScrollArea className="flex-1" edge="gutter">
      <ul aria-busy={busy} className="flex flex-col gap-2 p-0.5">
        {logs.map((log) => (
          <li
            key={log.id}
            className="relative flex flex-wrap items-center gap-3 rounded-xl border border-kumo-line bg-kumo-base p-4 focus-within:ring-2 focus-within:ring-kumo-brand/40 hover:bg-kumo-tint"
          >
            <button
              type="button"
              disabled={busy}
              aria-label={`${t("logsOpen")} ${log.name}`}
              className="absolute inset-0 cursor-pointer rounded-xl focus:outline-hidden focus-visible:ring-2 focus-visible:ring-kumo-brand focus-visible:ring-inset"
              onClick={() => onOpen(log)}
            />
            <input
              type="checkbox"
              className="relative z-10"
              aria-label={log.name}
              disabled={busy}
              checked={selected.has(log.id)}
              onChange={() => onToggle(log.id)}
            />
            <div className="flex min-w-0 flex-1 flex-col">
              <Text>
                {log.kind === "launcher"
                  ? t("logsLauncherKind")
                  : t("logsRunKind")}
                {log.current ? ` · ${t("logsCurrent")}` : ""}
              </Text>
              <Text variant="secondary">
                {log.name} · {formatBytes(log.size)}
                {log.started
                  ? ` · ${new Date(log.started).toLocaleString()}`
                  : ""}
              </Text>
            </div>
          </li>
        ))}
      </ul>
    </ScrollArea>
  );
}
