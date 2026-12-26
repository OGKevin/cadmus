"use client";

import { Badge } from "@/components/badge";
import { Button } from "@cloudflare/kumo/components/button";
import { Collapsible } from "@cloudflare/kumo/components/collapsible";
import { Text } from "@cloudflare/kumo/components/text";
import { CodeHighlighted } from "@cloudflare/kumo/code";
import { CaretRightIcon } from "@phosphor-icons/react";
import { copyText, type JsonRow } from "@/lib/companion-logs";
import { LEVEL_TEXT } from "./levels";
import { useCopied } from "./use-copied";

export function LogLineSummary({ row }: { row: JsonRow }) {
  return (
    <>
      <span
        className={`font-semibold ${LEVEL_TEXT[row.level.toLowerCase()] ?? ""}`}
      >
        {row.level}
      </span>
      <span className="text-kumo-muted">{row.timestamp}</span>
      {row.target ? (
        <Badge className="max-w-56 align-baseline font-mono">
          <span title={row.target} className="truncate">
            {row.target}
          </span>
        </Badge>
      ) : null}
      <span className="break-all">{row.message}</span>
    </>
  );
}

export function JsonLine({
  row,
  open,
  disabled,
  cut,
  onToggle,
  showEntry,
  hideEntry,
  copy,
  copied,
}: {
  row: JsonRow;
  open: boolean;
  disabled: boolean;
  cut: string;
  onToggle: () => void;
  showEntry: string;
  hideEntry: string;
  copy: string;
  copied: string;
}) {
  const [didCopy, setDidCopy] = useCopied<true>();

  async function onCopy() {
    if (await copyText(row.pretty)) setDidCopy(true);
  }

  return (
    <Collapsible.Root
      open={open}
      onOpenChange={onToggle}
      className="flex flex-col gap-1"
    >
      <Collapsible.Trigger
        disabled={disabled}
        className="flex w-full cursor-pointer flex-wrap items-baseline gap-2 rounded-md px-1 py-0.5 text-left hover:bg-kumo-tint"
      >
        <CaretRightIcon
          aria-hidden
          size={12}
          className={open ? "rotate-90 text-kumo-muted" : "text-kumo-muted"}
        />
        <LogLineSummary row={row} />
        <span className="ml-auto text-kumo-muted underline decoration-dotted">
          {open ? hideEntry : showEntry}
        </span>
      </Collapsible.Trigger>
      <Collapsible.Panel className="flex flex-col gap-1 rounded-lg border border-kumo-line bg-kumo-tint/50 p-2">
        <div className="flex justify-end">
          <Button
            type="button"
            size="xs"
            variant="secondary"
            onClick={() => void onCopy()}
          >
            {didCopy !== null ? copied : copy}
          </Button>
        </div>
        {cut ? <Text variant="secondary">{cut}</Text> : null}
        <CodeHighlighted
          code={row.pretty}
          lang="json"
          variant="plain"
          className="[&_pre]:!text-xs [&_pre]:!leading-4 [&_pre]:!whitespace-pre-wrap [&_pre]:!break-all"
        />
      </Collapsible.Panel>
    </Collapsible.Root>
  );
}
