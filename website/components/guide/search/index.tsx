"use client";

import { Button } from "@cloudflare/kumo/components/button";
import { Input } from "@cloudflare/kumo/components/input";
import { LayerDialog } from "@cloudflare/kumo/components/layer-dialog";
import { MagnifyingGlassIcon } from "@phosphor-icons/react";
import { useTranslations } from "next-intl";
import {
  useCallback,
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
} from "react";
import { loadDocsSearchIndex } from "@/lib/search/load";
import { searchDocs, type SearchHit } from "@/lib/search/search";
import { cleanSearchText } from "@/lib/search/text";
import type { DocsSearchIndex } from "@/lib/search/types";

type Status = "idle" | "loading" | "ready" | "error";

export type GuideSearchProps = {
  locale: string;
  loadIndex?: () => Promise<DocsSearchIndex>;
  onNavigate?: (url: string) => void;
  open?: boolean;
  onOpenChange?: (open: boolean) => void;
  hideTrigger?: boolean;
};

let shortcutClaimed = false;
let openDialogCount = 0;

export function GuideSearch({
  locale,
  loadIndex = loadDocsSearchIndex,
  onNavigate,
  open: controlledOpen,
  onOpenChange,
  hideTrigger = false,
}: GuideSearchProps) {
  const t = useTranslations("guideSearch");
  const [internalOpen, setInternalOpen] = useState(false);
  const dialogOpen = controlledOpen ?? internalOpen;
  const [status, setStatus] = useState<Status>("idle");
  const [index, setIndex] = useState<DocsSearchIndex | null>(null);
  const [query, setQuery] = useState("");
  const [active, setActive] = useState(0);
  const attempted = useRef(false);
  const requestId = useRef(0);
  const inputRef = useRef<HTMLInputElement | null>(null);
  const listId = useId();

  const requestLoad = useCallback(() => {
    const current = ++requestId.current;
    attempted.current = true;
    setStatus("loading");
    loadIndex()
      .then((data) => {
        if (current !== requestId.current) return;
        setIndex(data);
        setStatus("ready");
      })
      .catch(() => {
        if (current !== requestId.current) return;
        setStatus("error");
      });
  }, [loadIndex]);

  useEffect(() => {
    if (dialogOpen && !index && !attempted.current) requestLoad();
  }, [dialogOpen, index, requestLoad]);

  useEffect(() => {
    if (!dialogOpen) return;
    openDialogCount += 1;
    return () => {
      openDialogCount -= 1;
    };
  }, [dialogOpen]);

  const setDialogOpen = useCallback(
    (next: boolean) => {
      if (controlledOpen === undefined) setInternalOpen(next);
      onOpenChange?.(next);
    },
    [controlledOpen, onOpenChange],
  );

  useEffect(() => {
    if (hideTrigger) return;
    function onKeyDown(event: KeyboardEvent) {
      if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "k") {
        event.preventDefault();
        if (openDialogCount > 0 || shortcutClaimed) return;
        shortcutClaimed = true;
        window.setTimeout(() => {
          shortcutClaimed = false;
        }, 0);
        setDialogOpen(true);
      }
    }
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [hideTrigger, setDialogOpen]);

  const groups = useMemo(
    () =>
      index !== null && status === "ready"
        ? searchDocs(index, locale, query)
        : [],
    [index, status, locale, query],
  );

  const rows = useMemo(() => {
    let cursor = 0;
    return groups.map((group) => ({
      group,
      hits: group.hits.map((hit) => ({ hit, position: cursor++ })),
    }));
  }, [groups]);

  const hits = useMemo(() => rows.flatMap((row) => row.hits), [rows]);
  const safeActive = hits.length === 0 ? 0 : Math.min(active, hits.length - 1);
  const activeHit = hits[safeActive]?.hit;

  useEffect(() => {
    if (!dialogOpen || !activeHit) return;
    document
      .querySelector<HTMLElement>('[data-guide-search-hit][data-active="true"]')
      ?.scrollIntoView({ block: "nearest" });
  }, [activeHit, dialogOpen]);

  function openHit(hit: SearchHit) {
    setDialogOpen(false);
    if (onNavigate) {
      onNavigate(hit.url);
      return;
    }
    window.location.assign(hit.url);
  }

  function onInputKeyDown(event: React.KeyboardEvent<HTMLInputElement>) {
    if (event.key === "Escape") {
      event.preventDefault();
      setDialogOpen(false);
      return;
    }
    if (event.key === "ArrowDown") {
      event.preventDefault();
      if (hits.length > 0) setActive((safeActive + 1) % hits.length);
      return;
    }
    if (event.key === "ArrowUp") {
      event.preventDefault();
      if (hits.length > 0) {
        setActive(safeActive <= 0 ? hits.length - 1 : safeActive - 1);
      }
      return;
    }
    if (event.key === "Enter") {
      event.preventDefault();
      const hit = hits[safeActive];
      if (hit) openHit(hit.hit);
    }
  }

  return (
    <LayerDialog.Root open={dialogOpen} onOpenChange={setDialogOpen}>
      {hideTrigger ? null : (
        <LayerDialog.Trigger
          render={(props) => (
            <Button
              {...props}
              aria-label={t("trigger")}
              icon={<MagnifyingGlassIcon size={18} />}
              shape="square"
              size="sm"
              variant="secondary"
            />
          )}
        />
      )}
      <LayerDialog.Content
        size="xl"
        closeLabel={t("close")}
        initialFocus={inputRef}
      >
        <LayerDialog.Title>{t("title")}</LayerDialog.Title>
        <LayerDialog.Body>
          <div className="flex flex-col gap-3">
            <Input
              aria-activedescendant={
                activeHit ? `${listId}-hit-${safeActive}` : undefined
              }
              aria-controls={listId}
              aria-label={t("input")}
              autoComplete="off"
              onKeyDown={onInputKeyDown}
              onChange={(event) => {
                setQuery(event.target.value);
                setActive(0);
              }}
              placeholder={t("placeholder")}
              ref={inputRef}
              value={query}
            />
            {query.trim().length === 0 ? (
              <p className="px-1 py-3 text-sm text-kumo-subtle">{t("hint")}</p>
            ) : status === "loading" ? (
              <p className="px-1 py-3 text-sm text-kumo-subtle">
                {t("loading")}
              </p>
            ) : status === "error" ? (
              <div
                className="flex flex-wrap items-center gap-3 rounded-lg bg-kumo-danger-tint px-3 py-3 text-sm text-kumo-danger"
                role="alert"
              >
                <span>{t("error")}</span>
                <Button onClick={requestLoad} size="sm" variant="secondary">
                  {t("retry")}
                </Button>
              </div>
            ) : hits.length === 0 ? (
              <p className="px-1 py-3 text-sm text-kumo-subtle">{t("empty")}</p>
            ) : (
              <div
                className="min-h-0 max-h-[55vh] overflow-y-auto"
                id={listId}
                role="listbox"
              >
                {rows.map(({ group, hits: groupHits }) => (
                  <div
                    key={group.page.id}
                    role="group"
                    aria-label={group.page.title}
                  >
                    <p className="px-3 pb-1 pt-3 text-xs font-medium text-kumo-subtle">
                      {group.page.title} · {group.page.section}
                    </p>
                    {groupHits.map(({ hit, position }) => (
                      <a
                        aria-selected={position === safeActive}
                        className={`block rounded-lg px-3 py-2 text-sm ${
                          position === safeActive
                            ? "bg-kumo-tint text-kumo-default"
                            : "text-kumo-strong"
                        }`}
                        data-active={position === safeActive}
                        data-guide-search-hit=""
                        href={hit.url}
                        id={`${listId}-hit-${position}`}
                        key={hit.id}
                        onClick={(event) => {
                          event.preventDefault();
                          openHit(hit);
                        }}
                        role="option"
                      >
                        <span className="block font-medium">
                          {cleanSearchText(hit.title)}
                        </span>
                        {hit.content ? (
                          <span className="mt-0.5 block text-xs text-kumo-subtle">
                            {hit.content}
                          </span>
                        ) : null}
                      </a>
                    ))}
                  </div>
                ))}
              </div>
            )}
          </div>
        </LayerDialog.Body>
      </LayerDialog.Content>
    </LayerDialog.Root>
  );
}
