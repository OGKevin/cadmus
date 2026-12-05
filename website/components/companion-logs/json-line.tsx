"use client";

import { Button } from "@cloudflare/kumo/components/button";
import { Text } from "@cloudflare/kumo/components/text";
import { useMemo } from "react";
import { copyText, highlightJson, type JsonRow } from "@/lib/companion-logs";
import { JSON_TOKEN_TEXT, LEVEL_TEXT } from "./levels";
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
        <span
          title={row.target}
          className="inline-block max-w-56 truncate rounded-full bg-kumo-fill px-2 py-0.5 align-baseline font-mono text-kumo-default"
        >
          {row.target}
        </span>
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
  const tokens = useMemo(() => highlightJson(row.pretty), [row.pretty]);

  async function onCopy() {
    if (await copyText(row.pretty)) setDidCopy(true);
  }

  return (
    <div className="flex flex-col gap-1">
      <button
        type="button"
        disabled={disabled}
        className="flex w-full cursor-pointer flex-wrap items-baseline gap-2 rounded-md px-1 py-0.5 text-left hover:bg-kumo-tint"
        onClick={onToggle}
        aria-expanded={open}
      >
        <span aria-hidden className="text-kumo-muted">
          {open ? "▾" : "▸"}
        </span>
        <LogLineSummary row={row} />
        <span className="ml-auto text-kumo-muted underline decoration-dotted">
          {open ? hideEntry : showEntry}
        </span>
      </button>
      {open ? (
        <div className="flex flex-col gap-1 rounded-lg border border-kumo-line bg-kumo-tint/50 p-2">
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
          <pre className="break-all whitespace-pre-wrap">
            {tokens.map((token, index) =>
              token.kind === "plain" ? (
                token.text
              ) : (
                <span
                  key={`${index}:${token.kind}`}
                  className={JSON_TOKEN_TEXT[token.kind] ?? ""}
                >
                  {token.text}
                </span>
              ),
            )}
          </pre>
        </div>
      ) : null}
    </div>
  );
}
