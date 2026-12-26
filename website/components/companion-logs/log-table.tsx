"use client";

import { Button } from "@cloudflare/kumo/components/button";
import { Badge } from "@/components/badge";
import { ScrollArea } from "@/components/scrollbar/scroll-area";
import { cn } from "@cloudflare/kumo";
import { Empty } from "@cloudflare/kumo/components/empty";
import { Table } from "@cloudflare/kumo/components/table";
import { CaretDownIcon, CaretRightIcon, XIcon } from "@phosphor-icons/react";
import type { VirtualItem, Virtualizer } from "@tanstack/react-virtual";
import { useTranslations } from "next-intl";
import {
  type CSSProperties,
  type RefObject,
  useLayoutEffect,
  useMemo,
  useState,
} from "react";
import type { LogLine } from "@/lib/companion";
import {
  type JsonRow,
  columnChars,
  describeLogLine,
  fieldValues,
  formatBytes,
  formatLogDatetime,
  formatLogTime,
  shortTarget,
} from "@/lib/companion-logs";
import { matchedField } from "@/lib/log-search";
import { clickedRow } from "./clicked-row";
import { FieldMenu, type RowActions } from "./field-menu";
import { Highlight } from "./highlight";
import { LEVEL_TEXT } from "./levels";
import { LogDetails } from "./log-details";
import type { useLineSelection } from "./use-line-selection";

export const LOG_HEADER_HEIGHT = 25;

const NARROW_BELOW = 768;
const MESSAGE_MAX_CHARS = 60;

type ColumnWidth = { key: string; chars: number };

type Selection = ReturnType<typeof useLineSelection>;

function cellWidth(chars: number): CSSProperties {
  return { width: `calc(${chars}ch + 1rem)` };
}

function toggleOffset(current: Set<number>, offset: number): Set<number> {
  const next = new Set(current);
  if (!next.delete(offset)) next.add(offset);
  return next;
}

function useNarrowLayout(scrollRef: RefObject<HTMLDivElement | null>): boolean {
  const [narrow, setNarrow] = useState(false);
  useLayoutEffect(() => {
    const root = scrollRef.current;
    if (!root) return;
    const observer = new ResizeObserver(() =>
      setNarrow(root.clientWidth < NARROW_BELOW),
    );
    observer.observe(root);
    return () => observer.disconnect();
  }, [scrollRef]);
  return narrow;
}

function MessageText({
  text,
  cut,
  wrap,
  narrow,
  searchText,
  matched,
}: {
  text: string;
  cut: string;
  wrap: boolean;
  narrow: boolean;
  searchText: string;
  matched: { key: string; value: string } | null;
}) {
  const matchedText = matched ? (
    <span className="ml-2 text-kumo-subtle">
      {matched.key}=
      <Highlight value={matched.value} text={searchText} />
    </span>
  ) : null;
  return (
    <span
      className={cn(
        "flex min-w-0 gap-2",
        wrap ? "items-start" : "items-center",
      )}
    >
      {wrap || narrow ? (
        <span
          className={cn(
            "min-w-0 flex-1",
            wrap ? "whitespace-pre-wrap break-words" : "line-clamp-2",
          )}
        >
          <Highlight value={text} text={searchText} />
          {matchedText}
        </span>
      ) : matched ? (
        <span className="flex min-w-0 flex-1 items-center">
          <span className="min-w-0 flex-1 truncate">
            <Highlight value={text} text={searchText} />
          </span>
          <span className="ml-2 min-w-0 truncate text-kumo-subtle">
            {matched.key}=
            <Highlight value={matched.value} text={searchText} />
          </span>
        </span>
      ) : (
        <span className="min-w-0 flex-1 truncate">
          <Highlight value={text} text={searchText} />
        </span>
      )}
      {cut ? <Badge className="shrink-0 whitespace-nowrap">{cut}</Badge> : null}
    </span>
  );
}

function LogHeader({
  selecting,
  narrow,
  tableColumns,
  messageChars,
  actions,
}: {
  selecting: boolean;
  narrow: boolean;
  tableColumns: ColumnWidth[];
  messageChars: number;
  actions: RowActions;
}) {
  const t = useTranslations("companion");
  return (
    <Table.Header
      variant="compact"
      sticky
      className="[&_th]:z-20 [&_th]:py-0.5"
    >
      <Table.Row style={{ height: LOG_HEADER_HEIGHT }}>
        {selecting ? (
          <Table.Head className="w-11">
            <span className="sr-only">{t("logsHeadSelected")}</span>
          </Table.Head>
        ) : (
          <Table.Head className="w-9">
            <span className="sr-only">{t("logsHeadDetails")}</span>
          </Table.Head>
        )}
        <Table.Head style={cellWidth(narrow ? 8 : 19)}>
          {t("logsHeadDatetime")}
        </Table.Head>
        <Table.Head style={cellWidth(narrow ? 1 : 5)}>
          <span className={narrow ? "sr-only" : undefined}>
            {t("logsHeadLevel")}
          </span>
        </Table.Head>
        {narrow ? null : (
          <Table.Head style={cellWidth(24)}>{t("logsHeadTarget")}</Table.Head>
        )}
        <Table.Head
          style={tableColumns.length > 0 ? cellWidth(messageChars) : undefined}
        >
          {t("logsHeadMessage")}
        </Table.Head>
        {tableColumns.map((column) => (
          <Table.Head key={column.key} style={cellWidth(column.chars)}>
            <span className="inline-flex items-center gap-1">
              {column.key}
              <Button
                size="xs"
                variant="ghost"
                shape="square"
                title={t("logsRemoveNamedColumn", { name: column.key })}
                icon={XIcon}
                onClick={() => actions.toggleColumn(column.key)}
              />
            </span>
          </Table.Head>
        ))}
        {tableColumns.length > 0 ? <Table.Head /> : null}
      </Table.Row>
    </Table.Header>
  );
}

function LogRow({
  item,
  line,
  row,
  narrow,
  wrap,
  locked,
  selection,
  actions,
  tableColumns,
  spanAll,
  open,
  searchText,
  onToggle,
  virtualizer,
}: {
  item: VirtualItem;
  line: LogLine;
  row: JsonRow | null;
  narrow: boolean;
  wrap: boolean;
  locked: boolean;
  selection: Selection;
  actions: RowActions;
  tableColumns: ColumnWidth[];
  spanAll: number;
  open: boolean;
  searchText: string;
  onToggle: (offset: number) => void;
  virtualizer: Virtualizer<HTMLDivElement, Element>;
}) {
  const t = useTranslations("companion");
  const { selecting, picked } = selection;
  const level = row ? row.level.toLowerCase() : "";
  const levelText = Object.hasOwn(LEVEL_TEXT, level)
    ? LEVEL_TEXT[level]
    : undefined;
  const opened = open && !selecting;
  const checked = picked.has(line.offset);
  const cut =
    line.cutFrom > 0
      ? t("logsLineCut", { size: formatBytes(line.cutFrom) })
      : "";
  const under =
    narrow && row
      ? row.fields.filter((field) => actions.columns.includes(field.key))
      : [];
  const matched = row
    ? matchedField(row.message, row.fields, searchText)
    : undefined;
  const hiddenMatch =
    matched && !actions.columns.includes(matched.key) ? matched : null;
  return (
    <Table.Body
      data-index={item.index}
      data-log-offset={line.offset}
      ref={virtualizer.measureElement}
      onPointerEnter={
        selecting && !locked
          ? () => selection.extendSelection(line.offset)
          : undefined
      }
      className={
        selecting ? "select-none [&_button]:pointer-events-none" : undefined
      }
    >
      <Table.Row
        variant={checked ? "selected" : "default"}
        className={cn(
          "cursor-pointer align-top hover:bg-kumo-tint",
          level === "error" && "bg-kumo-danger-tint/50",
          level === "warn" && "bg-kumo-warning-tint/50",
          (opened || checked) && "bg-kumo-tint",
        )}
        onClick={(event) => {
          if (selecting || !clickedRow(event)) return;
          onToggle(line.offset);
        }}
      >
        {selecting ? (
          <Table.CheckCell
            data-log-checkbox
            style={{ touchAction: "none" }}
            className="w-11 [&>*]:pointer-events-none"
            label={line.text.slice(0, 120)}
            checked={checked}
            disabled={locked}
            onCheckedChange={() => selection.togglePicked(line.offset)}
          />
        ) : (
          <Table.Cell>
            <Button
              size="xs"
              variant="ghost"
              shape="square"
              title={opened ? t("logsHideDetails") : t("logsShowDetails")}
              icon={opened ? CaretDownIcon : CaretRightIcon}
              aria-expanded={opened}
              onClick={() => onToggle(line.offset)}
            />
          </Table.Cell>
        )}
        {row ? (
          <>
            <Table.Cell className="whitespace-nowrap text-kumo-subtle">
              {narrow
                ? formatLogTime(row.timestamp)
                : formatLogDatetime(row.timestamp)}
            </Table.Cell>
            <Table.Cell className={cn("uppercase", levelText)}>
              {narrow ? (
                <>
                  <span aria-hidden>{row.level.slice(0, 1)}</span>
                  <span className="sr-only">{row.level}</span>
                </>
              ) : (
                row.level
              )}
            </Table.Cell>
            {narrow ? null : (
              <Table.Cell
                title={row.target}
                className="truncate text-kumo-subtle"
              >
                {shortTarget(row.target)}
              </Table.Cell>
            )}
            <Table.Cell>
              <MessageText
                text={row.message}
                cut={cut}
                wrap={wrap}
                narrow={narrow}
                searchText={searchText}
                matched={hiddenMatch}
              />
              {under.map((field) => (
                <span key={field.key} className="flex">
                  <FieldMenu field={field} actions={actions}>
                    <span className="text-kumo-subtle">{field.key}=</span>
                    <Highlight value={field.value} text={searchText} />
                  </FieldMenu>
                </span>
              ))}
            </Table.Cell>
            {tableColumns.map((column) => {
              const field = row.fields.find(
                (entry) => entry.key === column.key,
              );
              return (
                <Table.Cell key={column.key}>
                  {field ? (
                    <FieldMenu field={field} actions={actions}>
                      <Highlight
                        value={field.value === "" ? '""' : field.value}
                        text={searchText}
                      />
                    </FieldMenu>
                  ) : null}
                </Table.Cell>
              );
            })}
            {tableColumns.length > 0 ? <Table.Cell /> : null}
          </>
        ) : (
          <Table.Cell colSpan={spanAll - 1}>
            <MessageText
              text={line.text}
              cut={cut}
              wrap={wrap}
              narrow={narrow}
              searchText={searchText}
              matched={null}
            />
          </Table.Cell>
        )}
      </Table.Row>
      {opened ? (
        <Table.Row
          data-log-details
          className="border-y border-kumo-line bg-kumo-tint/50"
        >
          <Table.Cell colSpan={spanAll}>
            <div className="sticky left-2 max-w-[calc(100cqw-1rem)] py-1.5 @3xl:pl-[21ch]">
              <LogDetails
                line={line}
                row={row}
                actions={actions}
                searchText={searchText}
              />
            </div>
          </Table.Cell>
        </Table.Row>
      ) : null}
    </Table.Body>
  );
}

export function LogTable({
  lines,
  virtualizer,
  scrollRef,
  onScroll,
  selection,
  actions,
  searchText,
  wrap,
  locked,
  busy,
  empty,
  onRowLayoutChange,
}: {
  lines: LogLine[];
  virtualizer: Virtualizer<HTMLDivElement, Element>;
  scrollRef: RefObject<HTMLDivElement | null>;
  onScroll: () => void;
  selection: Selection;
  actions: RowActions;
  searchText: string;
  wrap: boolean;
  locked: boolean;
  busy: boolean;
  /** The log was read and no line matches. */
  empty: boolean;
  /** Called when wrapping, columns or the narrow layout change row heights. */
  onRowLayoutChange: () => void;
}) {
  const t = useTranslations("companion");
  const [expanded, setExpanded] = useState<Set<number>>(new Set());
  const narrow = useNarrowLayout(scrollRef);
  const showColumns = !narrow && actions.columns.length > 0;
  const measureKey = `${narrow ? "n" : "w"}|${wrap ? "w" : "l"}|${actions.columns.join("\u0000")}`;
  useLayoutEffect(() => {
    onRowLayoutChange();
  }, [measureKey, onRowLayoutChange]);
  const columnValues = useMemo(
    () => (showColumns ? fieldValues(lines) : null),
    [lines, showColumns],
  );
  const messageChars = useMemo(() => {
    if (!showColumns) return 0;
    let longest = 0;
    for (const line of lines) {
      const row = describeLogLine(line.text);
      const message = row ? row.message : line.text;
      longest = Math.max(longest, message.length);
    }
    return Math.min(longest, MESSAGE_MAX_CHARS);
  }, [lines, showColumns]);
  const tableColumns: ColumnWidth[] =
    showColumns && columnValues
      ? actions.columns.map((key) => ({
          key,
          chars: columnChars(key, columnValues.get(key)?.keys() ?? []),
        }))
      : [];
  const spanAll =
    (narrow ? 4 : 5) + (tableColumns.length > 0 ? tableColumns.length + 1 : 0);
  const chars = tableColumns.reduce(
    (sum, column) => sum + column.chars,
    48 + messageChars,
  );
  const minWidth =
    tableColumns.length > 0
      ? `calc(${chars}ch + ${6.25 + tableColumns.length}rem)`
      : undefined;
  const items = virtualizer.getVirtualItems();
  const before = (items[0]?.start ?? LOG_HEADER_HEIGHT) - LOG_HEADER_HEIGHT;
  const after =
    virtualizer.getTotalSize() -
    ((items.at(-1)?.end ?? LOG_HEADER_HEIGHT) - LOG_HEADER_HEIGHT);

  function toggleLine(offset: number) {
    setExpanded((current) => toggleOffset(current, offset));
  }

  return (
    <ScrollArea
      scrollRef={scrollRef}
      className="flex-1"
      headerHeight={LOG_HEADER_HEIGHT}
      data-log-scroll
      onScroll={onScroll}
      onPointerDown={selection.onListPointerDown}
      onPointerMove={selection.onListPointerMove}
      onPointerUp={selection.onListPointerUp}
      onPointerCancel={selection.onListPointerCancel}
      aria-busy={busy}
      style={{ overflowAnchor: "none" }}
    >
      <Table
        layout="fixed"
        style={{ minWidth }}
        className="font-mono text-sm leading-5 [&_td]:px-2 [&_td]:py-px [&_th]:px-2 [&_th]:py-0.5 [&_th]:text-sm"
      >
        <LogHeader
          selecting={selection.selecting}
          narrow={narrow}
          tableColumns={tableColumns}
          messageChars={messageChars}
          actions={actions}
        />
        <tbody aria-hidden style={{ height: before }} />
        {items.map((item) => {
          const line = lines[item.index];
          if (!line) return null;
          return (
            <LogRow
              key={item.key}
              item={item}
              line={line}
              row={describeLogLine(line.text)}
              narrow={narrow}
              wrap={wrap}
              locked={locked}
              selection={selection}
              actions={actions}
              tableColumns={tableColumns}
              spanAll={spanAll}
              open={expanded.has(line.offset)}
              searchText={searchText}
              onToggle={toggleLine}
              virtualizer={virtualizer}
            />
          );
        })}
        <tbody aria-hidden style={{ height: after }} />
      </Table>
      {empty ? <Empty size="sm" title={t("logsNoLines")} /> : null}
    </ScrollArea>
  );
}
