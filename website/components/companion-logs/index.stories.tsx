import type { Decorator, Meta, StoryObj } from "@storybook/nextjs-vite";
import type { ComponentProps } from "react";
import {
  expect,
  fireEvent,
  fn,
  screen,
  userEvent,
  waitFor,
  within,
} from "storybook/test";
import type {
  FieldFilter,
  LogDownloadEvent,
  LogFile,
  LogFilter,
  LogLine,
  LogPage,
  LogReadRequest,
  LogSeverity,
  LogSummary,
} from "@/lib/companion";
import { formatBytes, formatLogDatetime } from "@/lib/companion-logs";
import { LOG_COLUMNS_KEY, logColumnsStore } from "@/lib/log-columns-store";
import { NO_FILTER } from "@/lib/log-filter";
import { settle } from "@/lib/story-test";
import { CompanionLogs, type CompanionLogsApi } from "./index";
import {
  LOG_EDGE_HEIGHT,
  LOG_HEADER_HEIGHT,
  LOG_ROW_HEIGHT,
} from "./use-virtual-lines";

const NOW = "2026-11-16T07:00:00Z";

const currentRun: LogFile = {
  id: "01a20edc-8083-75d7-b900-35f14f330c68",
  kind: "run",
  name: "cadmus-01a20edc-8083-75d7-b900-35f14f330c68.json",
  size: 744_003_200,
  modified: NOW,
  started: "2026-11-16T06:59:00Z",
  current: true,
  runId: "01a20edc-8083-75d7-b900-35f14f330c68",
};

const olderRun: LogFile = {
  id: "01a1f426-9a23-7673-b3c4-b840e4ad2e1a",
  kind: "run",
  name: "cadmus-01a1f426-9a23-7673-b3c4-b840e4ad2e1a.json",
  size: 12_345_678,
  modified: "2026-11-15T07:00:00Z",
  started: "2026-11-15T07:00:00Z",
  current: false,
  runId: "01a1f426-9a23-7673-b3c4-b840e4ad2e1a",
};

const launcherLog: LogFile = {
  id: "info",
  kind: "launcher",
  name: "info.log",
  size: 1_204_224,
  modified: "2026-11-16T06:00:00Z",
  started: "",
  current: false,
  runId: "",
};

const sampleLines = [
  JSON.stringify({
    timestamp: "2026-11-16T07:00:00.000000Z",
    level: "INFO",
    fields: { message: "Cadmus started with ID test" },
    target: "cadmus_core::app",
  }),
  "cadmus.sh: launcher output that is not JSON",
  JSON.stringify({
    timestamp: "2026-11-16T07:00:02.000000Z",
    level: "DEBUG",
    fields: {
      message: "processing in state Cell { value: Data }",
      "log.target": "xml5ever::tokenizer",
      "log.line": 1000,
    },
    target: "xml5ever::tokenizer",
  }),
  JSON.stringify({
    timestamp: "2026-11-16T07:00:05.000000Z",
    level: "WARN",
    fields: { message: "slow import", path: "/mnt/onboard/Books/X.epub" },
    target: "cadmus_core::library",
  }),
  JSON.stringify({
    timestamp: "2026-11-16T07:00:09.000000Z",
    level: "ERROR",
    fields: { message: "Wi-Fi state changed to connected", attempt: 3 },
    target: "cadmus_core::device::wifi",
  }),
];

const fullPage: LogPage = {
  lines: sampleLines.map((text, index) => ({
    offset: index * 100,
    text,
    cutFrom: 0,
  })),
  start: 0,
  end: 400,
  scannedTo: 0,
  size: 400,
  partial: false,
};

const summary: LogSummary = {
  targets: [
    { target: "xml5ever::tokenizer", lines: 4001 },
    { target: "cadmus_core::library", lines: 210 },
    { target: "cadmus_core::device::wifi", lines: 48 },
  ],
  levels: [
    { level: "info", lines: 300 },
    { level: "debug", lines: 3900 },
    { level: "warn", lines: 40 },
    { level: "error", lines: 3 },
    { level: "trace", lines: 0 },
  ],
  fields: [
    { key: "log.target", lines: 4001 },
    { key: "log.line", lines: 4001 },
    { key: "path", lines: 210 },
    { key: "attempt", lines: 48 },
  ],
  lines: 4283,
  firstTimestamp: "2026-11-16T07:00:00.000000Z",
  lastTimestamp: "2026-11-16T07:42:11.000000Z",
  scanned: 4096,
  size: 4096,
  done: true,
};

function apiWith(overrides: Partial<CompanionLogsApi>): CompanionLogsApi {
  return {
    listLogs: async () => [currentRun, olderRun, launcherLog],
    readLogPage: async () => fullPage,
    summarizeLog: async (_token, _id, onSummary) => onSummary(summary),
    downloadLogs: async (_token, _ids, onEvent) => {
      const event: LogDownloadEvent = {
        read: 1024,
        total: 4096,
        data: new ArrayBuffer(0),
        fileName: "cadmus-logs-20261116T070000Z.zip",
      };
      onEvent(event);
    },
    ...overrides,
  };
}

type TestLine = {
  text: string;
  json: boolean;
  level: LogSeverity | "";
  target: string;
  fields: Record<string, string>;
};

function parseTestLine(text: string): TestLine {
  try {
    const value: unknown = JSON.parse(text);
    if (typeof value !== "object" || value === null) {
      throw new Error("not an object");
    }
    const record = value as Record<string, unknown>;
    const rawFields =
      typeof record.fields === "object" && record.fields !== null
        ? (record.fields as Record<string, unknown>)
        : {};
    const fields: Record<string, string> = {};
    for (const [key, raw] of Object.entries(rawFields)) {
      if (key === "message") continue;
      fields[key] = typeof raw === "string" ? raw : JSON.stringify(raw);
    }
    const level =
      typeof record.level === "string" ? record.level.toLowerCase() : "";
    const known = ["trace", "debug", "info", "warn", "error"];
    return {
      text,
      json: true,
      level: known.includes(level) ? (level as LogSeverity) : "",
      target: typeof record.target === "string" ? record.target : "",
      fields,
    };
  } catch {
    return { text, json: false, level: "", target: "", fields: {} };
  }
}

function targetMatches(target: string, wanted: string): boolean {
  return target === wanted || target.startsWith(`${wanted}::`);
}

function fieldMatches(line: TestLine, filter: FieldFilter): boolean {
  const has = Object.hasOwn(line.fields, filter.key);
  if (filter.match === "present") return has;
  const hit = has && line.fields[filter.key] === filter.value;
  return filter.match === "is" ? hit : !hit;
}

function passTestLine(line: TestLine, filter: LogFilter): boolean {
  if (
    filter.text !== "" &&
    !line.text.toLowerCase().includes(filter.text.toLowerCase())
  ) {
    return false;
  }
  if (!line.json) {
    return (
      filter.levels.length === 0 &&
      filter.targets.length === 0 &&
      !filter.fields.some((field) => field.match !== "isNot")
    );
  }
  if (
    filter.levels.length > 0 &&
    (line.level === "" || !filter.levels.includes(line.level))
  ) {
    return false;
  }
  if (
    filter.targets.length > 0 &&
    !filter.targets.some((target) => targetMatches(line.target, target))
  ) {
    return false;
  }
  if (
    filter.hiddenTargets.some((target) => targetMatches(line.target, target))
  ) {
    return false;
  }
  const wanted = new Map<string, FieldFilter[]>();
  for (const field of filter.fields) {
    if (field.match === "isNot") {
      if (!fieldMatches(line, field)) return false;
      continue;
    }
    const list = wanted.get(field.key) ?? [];
    list.push(field);
    wanted.set(field.key, list);
  }
  for (const list of wanted.values()) {
    if (!list.some((field) => fieldMatches(line, field))) return false;
  }
  return true;
}

function filterPage(page: LogPage, filter: LogFilter): LogPage {
  return {
    ...page,
    lines: page.lines.filter((line) =>
      passTestLine(parseTestLine(line.text), filter),
    ),
  };
}

const scanningPage: LogPage = {
  ...fullPage,
  lines: fullPage.lines.slice(0, 2),
  start: 200,
  end: 400,
  scannedTo: 200,
  partial: true,
};

const scanningRead = fn(async (_token: string, request: LogReadRequest) =>
  request.cursor === 200 ? new Promise<LogPage>(() => {}) : scanningPage,
);
const scanningApi = apiWith({ readLogPage: scanningRead });

const cutPage: LogPage = {
  ...fullPage,
  lines: [
    ...fullPage.lines,
    {
      offset: 500,
      text: JSON.stringify({
        timestamp: "2026-11-16T07:00:11.000000Z",
        level: "INFO",
        fields: { message: "a line too long to send whole" },
        target: "cadmus_core::app",
      }),
      cutFrom: 92_000,
    },
  ],
  end: 600,
  size: 600,
};

const PAGING_LINE_BYTES = 120;
const PAGING_LINE_COUNT = 240;
const PAGING_PAGE_SIZE = 40;
const PAGING_SIZE = PAGING_LINE_COUNT * PAGING_LINE_BYTES;
const PAGING_TIMESTAMP = "2026-11-27T07:00:00.000000Z";

function pagingLine(index: number): LogLine {
  const lengths = [40, 120, 240, 480, 80, 320];
  const message = "x".repeat(lengths[index % lengths.length]);
  return {
    offset: index * PAGING_LINE_BYTES,
    text: JSON.stringify({
      timestamp: PAGING_TIMESTAMP,
      level: index % 7 === 0 ? "WARN" : "INFO",
      fields: { message },
      target: "cadmus_core::paging",
    }),
    cutFrom: 0,
  };
}

function pagingPage(request: LogReadRequest): LogPage {
  const total = PAGING_SIZE;
  const span = PAGING_PAGE_SIZE * PAGING_LINE_BYTES;
  let start: number;
  let end: number;
  if (request.fromEnd) {
    end = total;
    start = Math.max(0, total - span);
  } else if (request.direction === "backward") {
    end = request.cursor;
    start = Math.max(0, end - span);
  } else {
    start = request.cursor;
    end = Math.min(total, start + span);
  }
  const first = Math.floor(start / PAGING_LINE_BYTES);
  const last = Math.ceil(end / PAGING_LINE_BYTES);
  const lines: LogLine[] = [];
  for (let index = first; index < last; index += 1) {
    lines.push(pagingLine(index));
  }
  return {
    lines,
    start,
    end,
    scannedTo: end,
    size: total,
    partial: false,
  };
}

const pagingSummary: LogSummary = {
  targets: [{ target: "cadmus_core::paging", lines: PAGING_LINE_COUNT }],
  levels: [
    { level: "trace", lines: 0 },
    { level: "debug", lines: 0 },
    {
      level: "info",
      lines: PAGING_LINE_COUNT - Math.ceil(PAGING_LINE_COUNT / 7),
    },
    { level: "warn", lines: Math.ceil(PAGING_LINE_COUNT / 7) },
    { level: "error", lines: 0 },
  ],
  fields: [],
  lines: PAGING_LINE_COUNT,
  firstTimestamp: PAGING_TIMESTAMP,
  lastTimestamp: PAGING_TIMESTAMP,
  scanned: PAGING_SIZE,
  size: PAGING_SIZE,
  done: true,
};

const pagingRead = fn(
  async (_token: string, request: LogReadRequest): Promise<LogPage> =>
    pagingPage(request),
);

const pagingLog: LogFile = {
  ...currentRun,
  id: "paging",
  name: "paging.json",
  size: PAGING_SIZE,
  current: false,
  runId: "paging",
};

const pagingApi = apiWith({
  readLogPage: pagingRead,
  summarizeLog: async (_token, _id, onSummary) => onSummary(pagingSummary),
});

const DENSE_LINE_COUNT = 100;
const DENSE_LINE_BYTES = 100;
const DENSE_SIZE = DENSE_LINE_COUNT * DENSE_LINE_BYTES;
const DENSE_TIMESTAMP = "2026-11-16T07:00:00.000000Z";

const denseLines: LogLine[] = Array.from(
  { length: DENSE_LINE_COUNT },
  (_, index) => ({
    offset: index * DENSE_LINE_BYTES,
    text: JSON.stringify({
      timestamp: DENSE_TIMESTAMP,
      level: index % 9 === 0 ? "WARN" : "INFO",
      fields: { message: `dense line ${index}` },
      target: "cadmus_core::dense",
    }),
    cutFrom: 0,
  }),
);

const densePage: LogPage = {
  lines: denseLines,
  start: 0,
  end: DENSE_SIZE,
  scannedTo: 0,
  size: DENSE_SIZE,
  partial: false,
};

const denseSummary: LogSummary = {
  targets: [{ target: "cadmus_core::dense", lines: DENSE_LINE_COUNT }],
  levels: [
    { level: "trace", lines: 0 },
    { level: "debug", lines: 0 },
    {
      level: "info",
      lines: DENSE_LINE_COUNT - Math.ceil(DENSE_LINE_COUNT / 9),
    },
    { level: "warn", lines: Math.ceil(DENSE_LINE_COUNT / 9) },
    { level: "error", lines: 0 },
  ],
  fields: [],
  lines: DENSE_LINE_COUNT,
  firstTimestamp: DENSE_TIMESTAMP,
  lastTimestamp: DENSE_TIMESTAMP,
  scanned: 512,
  size: DENSE_SIZE,
  done: false,
};

const denseLog: LogFile = {
  ...currentRun,
  id: "dense",
  name: "dense.json",
  size: DENSE_SIZE,
  current: false,
  runId: "dense",
};

const denseApi = apiWith({
  readLogPage: async () => densePage,
  summarizeLog: async (_token, _id, onSummary) => onSummary(denseSummary),
});

const longMessage = "the quick brown fox jumps over the lazy dog "
  .repeat(16)
  .trim();

const wrapPage: LogPage = {
  lines: [
    {
      offset: 0,
      text: JSON.stringify({
        timestamp: "2026-11-16T07:00:00.000000Z",
        level: "WARN",
        fields: { message: longMessage },
        target: "cadmus_core::wrap",
      }),
      cutFrom: 0,
    },
  ],
  start: 0,
  end: 100,
  scannedTo: 0,
  size: 100,
  partial: false,
};

const wrapApi = apiWith({ readLogPage: async () => wrapPage });

function stubClipboard() {
  const writeText = fn<Clipboard["writeText"]>(async () => {});
  const descriptor = Object.getOwnPropertyDescriptor(navigator, "clipboard");
  Object.defineProperty(navigator, "clipboard", {
    configurable: true,
    value: { writeText },
  });
  return {
    writeText,
    restore() {
      if (descriptor) {
        Object.defineProperty(navigator, "clipboard", descriptor);
      } else {
        Reflect.deleteProperty(navigator, "clipboard");
      }
    },
  };
}

type Frame = "phone" | "desktop";
type Args = ComponentProps<typeof CompanionLogs> & { frame: Frame };

const withFrame: Decorator<Args> = (Story, context) =>
  context.args.frame === "desktop" ? (
    <div className="mx-auto flex h-[900px] w-[1440px] flex-col overflow-hidden rounded-xl border border-kumo-line">
      <div className="flex items-center gap-2 border-b border-kumo-line bg-kumo-tint px-4 py-2">
        <span className="size-3 rounded-full bg-kumo-fill" />
        <span className="size-3 rounded-full bg-kumo-fill" />
        <span className="size-3 rounded-full bg-kumo-fill" />
        <span className="ml-3 flex-1 rounded-md bg-kumo-base px-3 py-1 text-xs text-kumo-subtle">
          http://cadmus.local/en/companion/
        </span>
      </div>
      <div className="flex min-h-0 flex-1 flex-col">
        <Story />
      </div>
    </div>
  ) : (
    <div className="mx-auto flex h-[844px] w-[390px] flex-col overflow-hidden rounded-[2.5rem] border-8 border-kumo-fill">
      <div className="flex min-h-0 flex-1 flex-col">
        <Story />
      </div>
    </div>
  );

/** The store outlives a story, so clearing `localStorage` is not enough. */
function forgetColumns() {
  for (const key of logColumnsStore.current()) logColumnsStore.toggle(key);
  window.localStorage.removeItem(LOG_COLUMNS_KEY);
}

const meta: Meta<Args> = {
  title: "Companion/Logs/Page",
  component: CompanionLogs,
  parameters: { layout: "fullscreen", pageChrome: true, siteHeader: false },
  decorators: [withFrame],
  render: ({ frame, ...props }) => (
    <CompanionLogs
      key={`${frame}-${props.initialLog?.id ?? "list"}`}
      {...props}
    />
  ),
  beforeEach: forgetColumns,
  args: { frame: "desktop", token: "123456", api: apiWith({}) },
  argTypes: {
    frame: { control: "inline-radio", options: ["phone", "desktop"] },
    api: { control: false },
  },
};

export default meta;
type Story = StoryObj<Args>;

const phone = { frame: "phone" } as const;

function rowOf(element: Element): HTMLElement {
  const row = element.closest<HTMLElement>("[data-log-offset]");
  if (!row) throw new Error("log row not found");
  return row;
}

function detailsOf(row: HTMLElement): HTMLElement {
  const details = row.querySelector<HTMLElement>("[data-log-details]");
  if (!details) throw new Error("log details not found");
  return details;
}

function headerTexts(canvasElement: HTMLElement): string[] {
  return within(canvasElement)
    .getAllByRole("columnheader")
    .map((header) => (header.textContent ?? "").trim());
}

function scrollAreaOf(canvasElement: HTMLElement): HTMLElement {
  const area = canvasElement.querySelector<HTMLElement>("[data-log-scroll]");
  if (!area) throw new Error("log scroll area not found");
  return area;
}

function fullyVisibleRows(canvasElement: HTMLElement): number {
  const area = scrollAreaOf(canvasElement);
  const bounds = area.getBoundingClientRect();
  return [...area.querySelectorAll<HTMLElement>("[data-log-offset]")].filter(
    (row) => {
      const box = row.getBoundingClientRect();
      return (
        box.height > 0 &&
        box.top >= bounds.top - 0.5 &&
        box.bottom <= bounds.bottom + 0.5
      );
    },
  ).length;
}

function escapeRegExp(text: string): string {
  return text.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

async function chooseColumnFromMenu(canvasElement: HTMLElement, key: string) {
  await userEvent.click(
    within(canvasElement).getByRole("button", { name: "Columns" }),
  );
  const item = await screen.findByRole("menuitemcheckbox", {
    name: new RegExp(`^${escapeRegExp(key)} \\(`),
  });
  await userEvent.click(item);
  await userEvent.keyboard("{Escape}");
  await waitFor(() => expect(screen.queryByRole("menu")).toBeNull());
}

const listSpy = fn(async () => [currentRun, olderRun, launcherLog]);

export const List: Story = {
  args: { api: apiWith({ listLogs: listSpy }) },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("checkbox", { name: currentRun.name });
    expect(listSpy).toHaveBeenCalledTimes(1);
    expect(canvas.getByText("3 logs")).toBeVisible();
    expect(canvas.getByRole("button", { name: "Download" })).toBeDisabled();
    expect(canvas.getByRole("button", { name: "Refresh" })).toBeEnabled();
    const selectAll = canvas.getByRole("checkbox", {
      name: "Select all logs",
    });
    expect(selectAll).not.toBeChecked();

    for (const log of [currentRun, olderRun, launcherLog]) {
      expect(canvas.getByRole("checkbox", { name: log.name })).toBeVisible();
      expect(
        canvas.getByRole("button", { name: `Open ${log.name}` }),
      ).toBeVisible();
    }

    await userEvent.click(
      canvas.getByRole("checkbox", { name: olderRun.name }),
    );
    expect(canvas.getByText("1 of 3 selected")).toBeVisible();
    expect(selectAll).toHaveAttribute("aria-checked", "mixed");
    expect(canvas.getByRole("button", { name: "Download" })).toBeEnabled();

    await userEvent.click(selectAll);
    expect(canvas.getByText("3 of 3 selected")).toBeVisible();
    expect(selectAll).toBeChecked();
    for (const log of [currentRun, olderRun, launcherLog]) {
      expect(canvas.getByRole("checkbox", { name: log.name })).toBeChecked();
    }

    await userEvent.click(selectAll);
    expect(canvas.getByText("3 logs")).toBeVisible();
    expect(selectAll).not.toBeChecked();
    for (const log of [currentRun, olderRun, launcherLog]) {
      expect(
        canvas.getByRole("checkbox", { name: log.name }),
      ).not.toBeChecked();
    }

    await userEvent.click(
      canvas.getByRole("checkbox", { name: olderRun.name }),
    );
    expect(canvas.getByText("1 of 3 selected")).toBeVisible();

    await userEvent.click(
      canvas.getByRole("button", { name: `Open ${currentRun.name}` }),
    );
    expect(await canvas.findByRole("button", { name: "Back" })).toBeVisible();
    expect(
      await canvas.findByText("Cadmus started with ID test", undefined, {
        timeout: 5000,
      }),
    ).toBeVisible();
    expect(canvas.queryByRole("button", { name: "Download" })).toBeNull();

    await userEvent.click(canvas.getByRole("button", { name: "Back" }));
    await waitFor(() =>
      expect(canvas.queryByRole("button", { name: "Back" })).toBeNull(),
    );
    expect(canvas.getByText("1 of 3 selected")).toBeVisible();
    expect(canvas.getByRole("button", { name: "Download" })).toBeEnabled();

    await userEvent.click(canvas.getByRole("button", { name: "Refresh" }));
    await waitFor(() => expect(listSpy).toHaveBeenCalledTimes(2));
    expect(
      await canvas.findByRole("checkbox", { name: currentRun.name }),
    ).toBeVisible();

    await userEvent.click(canvas.getByText(formatBytes(currentRun.size)));
    expect(await canvas.findByRole("button", { name: "Back" })).toBeVisible();
    await waitFor(() =>
      expect(canvas.queryByRole("button", { name: "Download" })).toBeNull(),
    );
  },
};

export const Selected: Story = {
  args: { initialSelected: [olderRun.id, launcherLog.id] },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const current = await canvas.findByRole("checkbox", {
      name: currentRun.name,
    });
    const older = canvas.getByRole("checkbox", { name: olderRun.name });
    const launcher = canvas.getByRole("checkbox", { name: launcherLog.name });
    expect(current).not.toBeChecked();
    expect(older).toBeChecked();
    expect(launcher).toBeChecked();
    expect(canvas.getByText("2 of 3 selected")).toBeVisible();
    expect(canvas.getByRole("button", { name: "Download" })).toBeEnabled();

    await userEvent.click(older);
    expect(canvas.getByText("1 of 3 selected")).toBeVisible();
    expect(older).not.toBeChecked();
    await userEvent.click(launcher);
    expect(canvas.getByText("3 logs")).toBeVisible();
    expect(launcher).not.toBeChecked();
    expect(canvas.getByRole("button", { name: "Download" })).toBeDisabled();
  },
};

export const PhoneList: Story = {
  args: { ...phone, api: apiWith({ listLogs: listSpy }) },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("checkbox", { name: currentRun.name });
    for (const log of [currentRun, olderRun, launcherLog]) {
      expect(canvas.getByText(log.name)).not.toBeVisible();
    }
    expect(
      canvas.getByText(new Date(currentRun.started).toLocaleString()),
    ).toBeVisible();
    expect(canvas.getByText("Launcher log")).toBeVisible();
    expect(canvas.getByText(formatBytes(currentRun.size))).toBeVisible();
    expect(canvas.getByText(formatBytes(launcherLog.size))).toBeVisible();
  },
};

export const Empty: Story = {
  tags: ["visual"],
  args: { api: apiWith({ listLogs: async () => [] }) },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    expect(
      await canvas.findByText(
        "No logs found. Logging may be off, or no logs have been written yet.",
      ),
    ).toBeVisible();
    expect(canvas.getByRole("button", { name: "Download" })).toBeDisabled();
    expect(canvas.getByRole("button", { name: "Refresh" })).toBeEnabled();
    expect(canvas.queryAllByRole("checkbox")).toHaveLength(0);
  },
};

const listErrorSpy = fn(async () => {
  throw new Error("Companion request failed: unavailable: api stopped");
});

export const ListError: Story = {
  tags: ["visual"],
  args: { api: apiWith({ listLogs: listErrorSpy }) },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    expect(await canvas.findByText("Could not load logs.")).toBeVisible();
    expect(
      canvas.getByText("Companion request failed: unavailable: api stopped"),
    ).toBeVisible();
    expect(listErrorSpy).toHaveBeenCalledTimes(1);
    const refresh = canvas.getByRole("button", { name: "Refresh" });
    expect(refresh).toBeEnabled();
    await userEvent.click(refresh);
    await waitFor(() => expect(listErrorSpy).toHaveBeenCalledTimes(2));
    await waitFor(() =>
      expect(
        canvas.getByText("Companion request failed: unavailable: api stopped"),
      ).toBeVisible(),
    );
    expect(canvas.getByText("Could not load logs.")).toBeVisible();
    await settle();
  },
};

export const Viewer: Story = {
  args: { initialLog: currentRun },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    expect(await canvas.findByRole("button", { name: "Back" })).toBeVisible();
    expect(canvas.getByRole("button", { name: "Columns" })).toBeVisible();
    expect(canvas.getByRole("button", { name: "Wrap lines" })).toBeVisible();
    expect(canvas.getByRole("button", { name: "Select lines" })).toBeVisible();
    expect(canvas.getByRole("button", { name: "Start" })).toBeVisible();
    expect(canvas.getByRole("button", { name: "End" })).toBeVisible();
    expect(canvas.getByRole("button", { name: "Refresh" })).toBeVisible();
    for (const [level, count] of [
      ["trace", 0],
      ["debug", 3900],
      ["info", 300],
      ["warn", 40],
      ["error", 3],
    ] as const) {
      expect(
        canvas.getByRole("button", {
          name: new RegExp(`^${level}\\s*${count}$`),
        }),
      ).toBeVisible();
    }
    expect(canvas.getByRole("combobox", { name: "Search" })).toBeVisible();

    expect(
      await canvas.findByText("Cadmus started with ID test", undefined, {
        timeout: 5000,
      }),
    ).toBeVisible();
    expect(
      canvas.getByText("cadmus.sh: launcher output that is not JSON"),
    ).toBeVisible();
    expect(
      canvas.getByText(formatLogDatetime("2026-11-16T07:00:00.000000Z")),
    ).toBeVisible();
    expect(canvas.getByText("cadmus_core::app")).toBeVisible();
    expect(await canvas.findByText(/4283 lines/)).toBeVisible();
    expect(
      await canvas.findByText(/Snapshot taken at \d\d:\d\d:\d\d/, undefined, {
        timeout: 5000,
      }),
    ).toBeVisible();

    expect(
      canvas.getAllByRole("button", { name: "Show details" }),
    ).toHaveLength(5);

    await userEvent.click(canvas.getByRole("button", { name: "Back" }));
    await waitFor(() =>
      expect(canvas.queryByRole("button", { name: "Back" })).toBeNull(),
    );
    expect(
      await canvas.findByRole("checkbox", { name: currentRun.name }),
    ).toBeVisible();
    expect(canvas.getByText("3 logs")).toBeVisible();
  },
};

export const PhoneViewer: Story = {
  args: { ...phone, initialLog: currentRun },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const message = await canvas.findByText(
      "Cadmus started with ID test",
      undefined,
      { timeout: 5000 },
    );
    expect(message).toBeVisible();
    const row = rowOf(message);
    const scope = within(row);
    const timestamp = "2026-11-16T07:00:00.000000Z";
    expect(
      scope.getByText(formatLogDatetime(timestamp).slice(11)),
    ).toBeVisible();
    expect(scope.queryByText(formatLogDatetime(timestamp))).toBeNull();
    expect(scope.queryByText(/cadmus_core::app/)).toBeNull();
  },
};

export const Dense: Story = {
  args: { initialLog: denseLog, api: denseApi },
  play: async ({ canvasElement }) => {
    await waitFor(
      () => expect(fullyVisibleRows(canvasElement)).toBeGreaterThanOrEqual(30),
      { timeout: 5000 },
    );
  },
};

export const PhoneDense: Story = {
  args: { ...phone, initialLog: denseLog, api: denseApi },
  play: async ({ canvasElement }) => {
    await waitFor(
      () => expect(fullyVisibleRows(canvasElement)).toBeGreaterThanOrEqual(25),
      { timeout: 5000 },
    );
  },
};

export const ViewerScanning: Story = {
  args: { initialLog: currentRun, api: scanningApi },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const status = await canvas.findByText(/Scanned/);
    expect(status).toBeVisible();
    const stop = canvas.getByRole("button", { name: "Stop" });
    expect(stop).toBeVisible();
    const search = canvas.getByRole("combobox", { name: "Search" });
    expect(search).toBeEnabled();
    expect(canvas.getByRole("button", { name: /^warn\s*40$/ })).toBeEnabled();
    const select = canvas.getByRole("button", { name: "Select lines" });
    expect(select).toHaveAttribute("aria-disabled", "true");
    for (const name of ["Start", "End"]) {
      expect(canvas.getByRole("button", { name })).toHaveAttribute(
        "aria-disabled",
        "true",
      );
    }
    expect(canvas.getByRole("button", { name: "Refresh" })).toBeDisabled();

    expect(
      await canvas.findByText("Cadmus started with ID test", undefined, {
        timeout: 5000,
      }),
    ).toBeVisible();

    await userEvent.click(stop);
    await waitFor(() => expect(canvas.queryByText(/Scanned/)).toBeNull());
    expect(canvas.queryByRole("button", { name: "Stop" })).toBeNull();
    await waitFor(() =>
      expect(select).not.toHaveAttribute("aria-disabled", "true"),
    );
    expect(search).toBeEnabled();
    expect(canvas.getByText("Cadmus started with ID test")).toBeVisible();
  },
};

export const SummaryScanning: Story = {
  args: {
    initialLog: currentRun,
    api: apiWith({
      summarizeLog: async (_token, _id, onSummary) =>
        onSummary({ ...summary, scanned: 1024, done: false }),
    }),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    expect(await canvas.findByText("Scanning 1.0 KB of 4.0 KB")).toBeVisible();
    expect(canvas.queryByText(/4283 lines/)).toBeNull();
    expect(
      await canvas.findByText("Cadmus started with ID test", undefined, {
        timeout: 5000,
      }),
    ).toBeVisible();
    expect(
      await canvas.findByText(/Snapshot taken at \d\d:\d\d:\d\d/, undefined, {
        timeout: 5000,
      }),
    ).toBeVisible();
    await waitFor(() =>
      expect(canvas.queryByRole("button", { name: "Stop" })).toBeNull(),
    );
    expect(canvas.getByText("Scanning 1.0 KB of 4.0 KB")).toBeVisible();
  },
};

export const CutLine: Story = {
  args: {
    initialLog: currentRun,
    api: apiWith({ readLogPage: async () => cutPage }),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const message = await canvas.findByText(
      "a line too long to send whole",
      undefined,
      { timeout: 5000 },
    );
    const row = rowOf(message);
    expect(within(row).getByText("Line cut, 90 KB")).toBeVisible();
    await userEvent.click(
      within(row).getByRole("button", { name: "Show details" }),
    );
    expect(
      within(row).getByRole("button", { name: "Hide details" }),
    ).toBeVisible();
    await waitFor(() =>
      expect(within(row).getAllByText("Line cut, 90 KB")).toHaveLength(2),
    );
    const details = within(detailsOf(row));
    await userEvent.click(details.getByRole("button", { name: "JSON" }));
    await waitFor(
      () =>
        expect(row.querySelector("pre")?.textContent).toContain(
          "a line too long to send whole",
        ),
      { timeout: 5000 },
    );
  },
};

export const OlderRun: Story = {
  args: { initialLog: olderRun },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    expect(await canvas.findByRole("button", { name: "Back" })).toBeVisible();
    expect(
      await canvas.findByText("Cadmus started with ID test", undefined, {
        timeout: 5000,
      }),
    ).toBeVisible();
    expect(await canvas.findByText(/4283 lines/)).toBeVisible();
    expect(canvas.queryByRole("button", { name: "Refresh" })).toBeNull();
    expect(canvas.queryByText(/Snapshot taken at/)).toBeNull();
  },
};

export const ExpandedLines: Story = {
  args: { initialLog: currentRun },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const firstMessage = await canvas.findByText(
      "processing in state Cell { value: Data }",
      undefined,
      { timeout: 5000 },
    );
    const firstRow = rowOf(firstMessage);
    await userEvent.click(
      within(firstRow).getByRole("button", { name: "Show details" }),
    );
    expect(
      within(firstRow).getByRole("button", { name: "Hide details" }),
    ).toBeVisible();
    const firstDetails = detailsOf(firstRow);
    expect(
      within(firstDetails).getByRole("button", { name: "Column log.target" }),
    ).toBeVisible();
    expect(
      within(firstDetails).getByRole("button", { name: "Column log.line" }),
    ).toBeVisible();
    expect(within(firstDetails).getByText("1000")).toBeVisible();

    const secondMessage = canvas.getByText("Wi-Fi state changed to connected");
    const secondRow = rowOf(secondMessage);
    await userEvent.click(secondMessage);
    expect(
      within(secondRow).getByRole("button", { name: "Hide details" }),
    ).toBeVisible();
    const secondDetails = detailsOf(secondRow);
    expect(
      within(secondDetails).getByRole("button", { name: "Column attempt" }),
    ).toBeVisible();
    expect(within(secondDetails).getByText("3")).toBeVisible();

    await userEvent.click(
      within(firstDetails).getByRole("button", { name: "JSON" }),
    );
    await waitFor(
      () =>
        expect(detailsOf(firstRow).querySelector("pre")?.textContent).toContain(
          '"message": "processing in state Cell { value: Data }"',
        ),
      { timeout: 5000 },
    );
    expect(
      within(detailsOf(firstRow)).getByRole("button", { name: "Fields" }),
    ).toBeVisible();

    const selectedMessage = canvas.getByText("slow import");
    const selectedRow = rowOf(selectedMessage);
    const textNode = selectedMessage.firstChild;
    if (!(textNode instanceof Text)) {
      throw new Error("message text node not found");
    }
    const selection = window.getSelection();
    if (!selection) throw new Error("no selection");
    const range = document.createRange();
    range.setStart(textNode, 0);
    range.setEnd(textNode, 4);
    selection.removeAllRanges();
    selection.addRange(range);
    await fireEvent.click(selectedMessage);
    expect(
      within(selectedRow).queryByRole("button", { name: "Hide details" }),
    ).toBeNull();
    expect(selectedRow.querySelector("[data-log-details]")).toBeNull();
    selection.removeAllRanges();
  },
};

export const ViewerExpanded: Story = {
  args: { initialLog: currentRun },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const message = await canvas.findByText(
      "Cadmus started with ID test",
      undefined,
      { timeout: 5000 },
    );
    const row = rowOf(message);
    await userEvent.click(
      within(row).getByRole("button", { name: "Show details" }),
    );
    const hide = within(row).getByRole("button", { name: "Hide details" });
    expect(hide).toBeVisible();
    expect(hide).toHaveAttribute("aria-expanded", "true");
    const details = within(detailsOf(row));
    expect(details.getByText("datetime (UTC)")).toBeVisible();
    expect(details.getByText("2026-11-16T07:00:00.000000Z")).toBeVisible();
    expect(details.getByRole("button", { name: "Copy" })).toBeVisible();
    await userEvent.click(details.getByRole("button", { name: "JSON" }));
    await waitFor(
      () =>
        expect(row.querySelector("pre")?.textContent).toContain(
          '"message": "Cadmus started with ID test"',
        ),
      { timeout: 5000 },
    );
    expect(
      within(detailsOf(row)).getByRole("button", { name: "Fields" }),
    ).toBeVisible();

    await userEvent.click(hide);
    expect(
      within(row).getByRole("button", { name: "Show details" }),
    ).toBeVisible();
    expect(row.querySelector("[data-log-details]")).toBeNull();
  },
};

export const ViewerSelecting: Story = {
  args: { initialLog: currentRun },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const user = userEvent.setup();
    const select = await canvas.findByRole(
      "button",
      { name: "Select lines" },
      { timeout: 5000 },
    );
    await waitFor(
      () => expect(select).not.toHaveAttribute("aria-disabled", "true"),
      { timeout: 5000 },
    );
    await userEvent.click(select);
    expect(await canvas.findByRole("button", { name: "Done" })).toBeVisible();
    expect(canvas.getByRole("button", { name: "Copy 0 lines" })).toBeDisabled();

    const label = sampleLines[0].slice(0, 120);
    const checkbox = await canvas.findByRole("checkbox", { name: label });
    expect(checkbox).not.toBeChecked();

    await userEvent.click(canvas.getByText("Cadmus started with ID test"));
    await waitFor(() => expect(checkbox).toBeChecked());
    expect(
      await canvas.findByRole("button", { name: "Copy 1 line" }),
    ).toBeEnabled();

    await user.keyboard("{Shift>}");
    await user.click(canvas.getByText("Wi-Fi state changed to connected"));
    await user.keyboard("{/Shift}");
    expect(
      await canvas.findByRole("button", { name: "Copy 5 lines" }),
    ).toBeEnabled();

    await userEvent.click(await canvas.findByRole("button", { name: "Done" }));
    expect(canvas.queryAllByRole("checkbox")).toHaveLength(0);
    expect(
      canvas.getByRole("button", { name: "Select lines" }),
    ).toHaveAttribute("aria-pressed", "false");

    await userEvent.click(canvas.getByRole("button", { name: "Select lines" }));
    expect(await canvas.findByRole("button", { name: "Done" })).toBeVisible();
    const from = canvas.getByText("processing in state Cell { value: Data }");
    const to = canvas.getByText("Wi-Fi state changed to connected");
    await user.pointer([
      { keys: "[MouseLeft>]", target: from },
      { target: to },
      { keys: "[/MouseLeft]" },
    ]);
    const copyThree = await canvas.findByRole("button", {
      name: "Copy 3 lines",
    });
    expect(copyThree).toBeEnabled();

    const clipboard = stubClipboard();
    try {
      await userEvent.click(copyThree);
      await waitFor(() =>
        expect(clipboard.writeText).toHaveBeenCalledWith(
          [sampleLines[2], sampleLines[3], sampleLines[4]].join("\n"),
        ),
      );
      expect(await canvas.findByRole("status")).toHaveTextContent(
        "Copied 3 lines",
      );
    } finally {
      clipboard.restore();
    }

    await userEvent.click(canvas.getByRole("button", { name: "Done" }));
    expect(canvas.queryAllByRole("checkbox")).toHaveLength(0);
    expect(
      canvas.getByRole("button", { name: "Select lines" }),
    ).toHaveAttribute("aria-pressed", "false");
  },
};

export const Columns: Story = {
  args: { initialLog: currentRun },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByText("Cadmus started with ID test", undefined, {
      timeout: 5000,
    });
    await chooseColumnFromMenu(canvasElement, "path");

    const attemptRow = rowOf(
      canvas.getByText("Wi-Fi state changed to connected"),
    );
    await userEvent.click(
      within(attemptRow).getByRole("button", { name: "Show details" }),
    );
    await userEvent.click(
      within(attemptRow).getByRole("button", { name: "Column attempt" }),
    );

    await waitFor(() => {
      const headers = headerTexts(canvasElement);
      expect(headers).toContain("path");
      expect(headers).toContain("attempt");
    });
    const headers = headerTexts(canvasElement);
    const messageIndex = headers.indexOf("message");
    expect(messageIndex).toBeGreaterThanOrEqual(0);
    expect(headers[messageIndex + 1]).toBe("path");
    expect(headers[messageIndex + 2]).toBe("attempt");

    const plainMessage = canvas.getByText("Cadmus started with ID test");
    const plainRow = plainMessage.closest("tr");
    if (!plainRow) throw new Error("log row not found");
    const cells = within(plainRow).getAllByRole("cell");
    const messageCell = cells.findIndex((cell) =>
      cell.textContent?.includes("Cadmus started with ID test"),
    );
    expect(messageCell).toBeGreaterThanOrEqual(0);
    expect(cells[messageCell + 1]?.textContent?.trim()).toBe("");
    expect(cells[messageCell + 2]?.textContent?.trim()).toBe("");

    await userEvent.click(canvas.getByRole("button", { name: "Back" }));
    await userEvent.click(
      await canvas.findByRole("button", { name: `Open ${olderRun.name}` }),
    );
    expect(
      await canvas.findByRole("button", { name: "Remove column path" }),
    ).toBeVisible();
    expect(
      canvas.getByRole("button", { name: "Remove column attempt" }),
    ).toBeVisible();

    await userEvent.click(
      canvas.getByRole("button", { name: "Remove column path" }),
    );
    await waitFor(() =>
      expect(
        canvas.queryByRole("button", { name: "Remove column path" }),
      ).toBeNull(),
    );
    await userEvent.click(
      canvas.getByRole("button", { name: "Remove column attempt" }),
    );
    await waitFor(() =>
      expect(
        canvas.queryByRole("button", { name: "Remove column attempt" }),
      ).toBeNull(),
    );
    expect(headerTexts(canvasElement)).not.toContain("path");
    expect(headerTexts(canvasElement)).not.toContain("attempt");
  },
};

export const PhoneColumns: Story = {
  args: { ...phone, initialLog: currentRun },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByText("Cadmus started with ID test", undefined, {
      timeout: 5000,
    });
    await chooseColumnFromMenu(canvasElement, "path");

    const findField = () => {
      const message = canvas.getByText("slow import");
      const row = rowOf(message);
      const field = [...within(row).getAllByRole("button")].find((button) =>
        button.textContent?.includes("path=/mnt/onboard/Books/X.epub"),
      );
      return { message, row, field };
    };

    await waitFor(() => expect(findField().field).toBeVisible());
    const { message, field } = findField();
    if (!field) throw new Error("path field not found");
    expect(field.getBoundingClientRect().top).toBeGreaterThan(
      message.getBoundingClientRect().top,
    );
    expect(within(rowOf(message)).getByText("path=")).toBeVisible();
    expect(headerTexts(canvasElement)).not.toContain("path");

    await chooseColumnFromMenu(canvasElement, "path");
    await waitFor(() => expect(findField().field).toBeUndefined());
  },
};

export const WrapLines: Story = {
  args: { initialLog: currentRun, api: wrapApi },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const message = await canvas.findByText(longMessage, undefined, {
      timeout: 5000,
    });
    const collapsed = message.closest("tr")?.getBoundingClientRect().height;
    if (collapsed === undefined) throw new Error("log row not found");
    expect(collapsed).toBeLessThan(40);
    const wrap = canvas.getByRole("button", { name: "Wrap lines" });
    expect(wrap).toHaveAttribute("aria-pressed", "false");
    await userEvent.click(wrap);
    expect(wrap).toHaveAttribute("aria-pressed", "true");
    await waitFor(() => {
      const row = canvas.getByText(longMessage).closest("tr");
      expect(row?.getBoundingClientRect().height ?? 0).toBeGreaterThan(
        collapsed * 2,
      );
    });
  },
};

const downloadProgressSpy = fn<CompanionLogsApi["downloadLogs"]>(
  async (_token, _ids, onEvent) => {
    onEvent({
      read: 32 * 1024 * 1024,
      total: 64 * 1024 * 1024,
      data: new ArrayBuffer(0),
      fileName: "cadmus-logs-20261116T070000Z.zip",
    });
    await new Promise<void>(() => {});
  },
);

export const DownloadProgress: Story = {
  args: {
    initialSelected: [olderRun.id],
    api: apiWith({ downloadLogs: downloadProgressSpy }),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(canvas.getByRole("button", { name: "Download" }));
    const downloading = await canvas.findByRole("button", {
      name: /Preparing 32 MB of 64 MB/,
    });
    expect(downloading).toBeDisabled();
    expect(canvas.getByRole("button", { name: "Cancel" })).toBeVisible();
    expect(
      canvas.getByRole("checkbox", { name: olderRun.name }),
    ).toHaveAttribute("aria-disabled", "true");
    expect(canvas.getByRole("button", { name: "Refresh" })).toBeDisabled();
    const list = canvasElement.querySelector<HTMLElement>("[aria-busy]");
    if (!list) throw new Error("log list scroll area not found");
    expect(list).toHaveAttribute("aria-busy", "true");

    expect(downloadProgressSpy).toHaveBeenCalledOnce();
    const [token, ids, , signal] = downloadProgressSpy.mock.calls[0] ?? [];
    expect(token).toBe("123456");
    expect(ids).toEqual([olderRun.id]);
    expect(signal).toBeInstanceOf(AbortSignal);

    await userEvent.click(canvas.getByRole("button", { name: "Cancel" }));
    await waitFor(() =>
      expect(canvas.queryByRole("button", { name: "Cancel" })).toBeNull(),
    );
    expect(signal?.aborted).toBe(true);
    expect(canvas.getByRole("button", { name: "Download" })).toBeEnabled();
    expect(list).toHaveAttribute("aria-busy", "false");
    expect(
      canvas.getByRole("checkbox", { name: olderRun.name }),
    ).not.toHaveAttribute("aria-disabled", "true");
    expect(canvas.getByRole("button", { name: "Refresh" })).toBeEnabled();
    expect(canvas.queryByText("Could not prepare the logs.")).toBeNull();
  },
};

/** Cancel stays inside the window while the progress text takes its room. */
export const PhoneDownload: Story = {
  args: { ...DownloadProgress.args, ...phone },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(canvas.getByRole("button", { name: "Download" }));
    const cancel = await canvas.findByRole("button", { name: "Cancel" });
    await canvas.findByRole("button", { name: /Preparing 32 MB of 64 MB/ });
    const list = canvasElement.querySelector("[aria-busy]");
    expect(cancel.getBoundingClientRect().right).toBeLessThanOrEqual(
      (list?.getBoundingClientRect().right ?? 0) - 11.5,
    );
    await userEvent.click(cancel);
  },
};

const downloadBusySpy = fn<CompanionLogsApi["downloadLogs"]>(async () => {
  throw Object.assign(new Error("another download is running"), {
    status: 500,
    code: "resource_exhausted",
  });
});

export const DownloadBusy: Story = {
  args: {
    initialSelected: [olderRun.id],
    api: apiWith({ downloadLogs: downloadBusySpy }),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(canvas.getByRole("button", { name: "Download" }));
    expect(
      await canvas.findByText(
        "Another log download is running. Try again shortly.",
      ),
    ).toBeVisible();
    const download = canvas.getByRole("button", { name: "Download" });
    await waitFor(() => expect(download).toBeEnabled());
    expect(canvas.queryByRole("button", { name: "Cancel" })).toBeNull();
    expect(downloadBusySpy).toHaveBeenCalledOnce();

    await userEvent.click(download);
    await waitFor(() => expect(downloadBusySpy).toHaveBeenCalledTimes(2));
    expect(
      await canvas.findByText(
        "Another log download is running. Try again shortly.",
      ),
    ).toBeVisible();
    await waitFor(() =>
      expect(canvas.getByRole("button", { name: "Download" })).toBeEnabled(),
    );
  },
};

const viewerErrorSpy = fn<CompanionLogsApi["readLogPage"]>(async () => {
  throw new Error("Companion request failed: unavailable: api stopped");
});

export const ViewerError: Story = {
  args: {
    initialLog: currentRun,
    api: apiWith({ readLogPage: viewerErrorSpy }),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    expect(
      await canvas.findByText(
        "Companion request failed: unavailable: api stopped",
      ),
    ).toBeVisible();
    expect(canvas.getByRole("button", { name: "Back" })).toBeVisible();
    expect(canvas.getByRole("button", { name: "Refresh" })).toBeEnabled();
    expect(canvas.getByRole("button", { name: "Start" })).toBeEnabled();
    expect(canvas.getByRole("button", { name: "End" })).toBeEnabled();
    expect(viewerErrorSpy).toHaveBeenCalledOnce();

    await userEvent.click(canvas.getByRole("button", { name: "Refresh" }));
    await waitFor(() => expect(viewerErrorSpy).toHaveBeenCalledTimes(2));
    await waitFor(() =>
      expect(
        canvas.getByText("Companion request failed: unavailable: api stopped"),
      ).toBeVisible(),
    );
  },
};

const summaryErrorSpy = fn<CompanionLogsApi["summarizeLog"]>(async () => {
  throw new Error("summary failed");
});

export const SummaryError: Story = {
  args: {
    initialLog: currentRun,
    api: apiWith({ summarizeLog: summaryErrorSpy }),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    expect(await canvas.findByText("Could not load logs.")).toBeVisible();
    const retry = canvas.getByRole("button", { name: "Try again" });
    expect(retry).toBeVisible();
    expect(summaryErrorSpy).toHaveBeenCalledOnce();
    expect(
      await canvas.findByText("Cadmus started with ID test", undefined, {
        timeout: 5000,
      }),
    ).toBeVisible();

    await userEvent.click(retry);
    await waitFor(() => expect(summaryErrorSpy).toHaveBeenCalledTimes(2));
    expect(await canvas.findByText("Could not load logs.")).toBeVisible();
  },
};

const downloadErrorSpy = fn<CompanionLogsApi["downloadLogs"]>(async () => {
  throw new Error("Companion request failed: unavailable: api stopped");
});

export const DownloadError: Story = {
  args: {
    initialSelected: [olderRun.id],
    api: apiWith({ downloadLogs: downloadErrorSpy }),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(canvas.getByRole("button", { name: "Download" }));
    expect(
      await canvas.findByText("Could not prepare the logs."),
    ).toBeVisible();
    expect(
      canvas.queryByText("Another log download is running. Try again shortly."),
    ).toBeNull();
    await waitFor(() =>
      expect(canvas.getByRole("button", { name: "Download" })).toBeEnabled(),
    );
    expect(downloadErrorSpy).toHaveBeenCalledOnce();
  },
};

function logScroller(canvasElement: HTMLElement): HTMLElement {
  const scroller =
    canvasElement.querySelector<HTMLElement>("[data-log-scroll]");
  if (!scroller) throw new Error("log scroller not found");
  return scroller;
}

/** Distance of a line from the top of the list, or null when not rendered. */
function lineTop(scroller: HTMLElement, offset: number): number | null {
  const row = scroller.querySelector(`[data-log-offset="${offset}"]`);
  if (!row) return null;
  return row.getBoundingClientRect().top - scroller.getBoundingClientRect().top;
}

/** Waits until the list has stopped placing its scroll position. */
async function scrollerStill(scroller: HTMLElement) {
  let previous = "";
  for (let still = 0; still < 10; ) {
    await new Promise(requestAnimationFrame);
    const state = `${scroller.scrollTop} ${scroller.scrollHeight}`;
    still = state === previous ? still + 1 : 0;
    previous = state;
  }
}

/** Scrolls to an end of the loaded lines and expects `offset` to stay put. */
async function expectPageLoadsInPlace(
  scroller: HTMLElement,
  scrollTop: number,
  offset: number,
) {
  const reads = pagingRead.mock.calls.length;
  scroller.scrollTop = scrollTop;
  await waitFor(() => expect(lineTop(scroller, offset)).not.toBeNull());
  const before = lineTop(scroller, offset) ?? Number.NaN;
  await waitFor(() =>
    expect(pagingRead.mock.calls.length).toBeGreaterThan(reads),
  );
  await waitFor(() => expect(scroller).toHaveAttribute("aria-busy", "false"));
  await scrollerStill(scroller);
  expect(pagingRead).toHaveBeenCalledTimes(reads + 1);
  expect(
    Math.abs((lineTop(scroller, offset) ?? Number.NaN) - before),
  ).toBeLessThanOrEqual(1);
}

export const Paging: Story = {
  args: { initialLog: pagingLog, api: pagingApi },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const scroller = logScroller(canvasElement);
    const last = PAGING_SIZE - PAGING_LINE_BYTES;
    const span = PAGING_PAGE_SIZE * PAGING_LINE_BYTES;
    expect(await canvas.findByText("240 lines · 28 KB")).toBeVisible();
    await waitFor(() => expect(lineTop(scroller, last)).not.toBeNull());
    await scrollerStill(scroller);
    expect(pagingRead).toHaveBeenCalledTimes(1);
    expect(pagingRead.mock.lastCall?.[1]).toMatchObject({
      logId: pagingLog.id,
      fromEnd: true,
      direction: "backward",
    });

    await expectPageLoadsInPlace(scroller, 0, PAGING_SIZE - span);
    expect(pagingRead.mock.lastCall?.[1]).toMatchObject({
      fromEnd: false,
      cursor: PAGING_SIZE - span,
      direction: "backward",
    });

    await userEvent.click(canvas.getByRole("button", { name: "Start" }));
    await waitFor(() => expect(lineTop(scroller, 0)).not.toBeNull());
    await scrollerStill(scroller);
    expect(pagingRead.mock.lastCall?.[1]).toMatchObject({
      fromEnd: false,
      cursor: 0,
      direction: "forward",
    });

    for (let end = span; end < PAGING_SIZE; end += span) {
      await expectPageLoadsInPlace(
        scroller,
        scroller.scrollHeight,
        end - PAGING_LINE_BYTES,
      );
      expect(pagingRead.mock.lastCall?.[1]).toMatchObject({
        fromEnd: false,
        cursor: end,
        direction: "forward",
      });
    }
    const reads = pagingRead.mock.calls.length;
    scroller.scrollTop = scroller.scrollHeight;
    await waitFor(() => expect(lineTop(scroller, last)).not.toBeNull());
    await scrollerStill(scroller);
    expect(pagingRead).toHaveBeenCalledTimes(reads);

    await userEvent.click(canvas.getByRole("button", { name: "End" }));
    await waitFor(() =>
      expect(pagingRead.mock.lastCall?.[1]).toMatchObject({
        fromEnd: true,
        direction: "backward",
      }),
    );
    await waitFor(() => expect(lineTop(scroller, last)).not.toBeNull());
  },
};

const slowReplies: ((page: LogPage) => void)[] = [];

/** Answers the first read at once and every later one when a story says so. */
const slowRead = fn(
  async (_token: string, request: LogReadRequest): Promise<LogPage> =>
    request.fromEnd
      ? pagingPage(request)
      : new Promise((resolve) => slowReplies.push(resolve)),
);

/** One reply of a scan that has more to read. */
async function replyPartly(lines: LogLine[], scannedTo: number) {
  await waitFor(() => expect(slowReplies.length).toBeGreaterThan(0));
  slowReplies.shift()?.({
    lines,
    start: scannedTo,
    end: scannedTo,
    scannedTo,
    size: PAGING_SIZE,
    partial: true,
  });
}

/** The reader can scroll on during a long scan and is not pulled back. */
export const ReadingDuringScan: Story = {
  args: { initialLog: pagingLog, api: apiWith({ readLogPage: slowRead }) },
  beforeEach: () => {
    slowReplies.length = 0;
  },
  play: async ({ canvasElement }) => {
    const scroller = logScroller(canvasElement);
    const span = PAGING_PAGE_SIZE * PAGING_LINE_BYTES;
    const first = PAGING_SIZE - span;
    await waitFor(() =>
      expect(lineTop(scroller, PAGING_SIZE - PAGING_LINE_BYTES)).not.toBeNull(),
    );
    await scrollerStill(scroller);
    scroller.scrollTop = 0;
    await waitFor(() => expect(slowReplies).toHaveLength(1));
    await scrollerStill(scroller);

    scroller.scrollTop = 110;
    const read = first + 8 * PAGING_LINE_BYTES;
    await scrollerStill(scroller);
    const before = lineTop(scroller, read) ?? Number.NaN;
    const found = [150, 100, 50].map((line) => [pagingLine(line)]);
    for (const [index, lines] of found.entries()) {
      await replyPartly(lines, first - (index + 1) * span);
      await waitFor(() => expect(slowReplies).toHaveLength(1));
      await scrollerStill(scroller);
      expect(
        Math.abs((lineTop(scroller, read) ?? Number.NaN) - before),
      ).toBeLessThanOrEqual(1);
    }
  },
};

/** The first line below the header, which is the one being read. */
function readLine(scroller: HTMLElement): number {
  const row = [
    ...scroller.querySelectorAll<HTMLElement>("[data-log-offset]"),
  ].find(
    (entry) =>
      entry.getBoundingClientRect().bottom -
        scroller.getBoundingClientRect().top >
      LOG_HEADER_HEIGHT,
  );
  return Number(row?.dataset.logOffset);
}

/** Pages that land while the reader keeps scrolling never move them back. */
export const ScrollingThroughLoads: Story = {
  args: {
    initialLog: pagingLog,
    api: apiWith({
      readLogPage: async (_token, request) => {
        await new Promise((resolve) => setTimeout(resolve, 50));
        return pagingPage(request);
      },
    }),
  },
  play: async ({ canvasElement }) => {
    const scroller = logScroller(canvasElement);
    const last = PAGING_SIZE - PAGING_LINE_BYTES;
    await waitFor(() => expect(lineTop(scroller, last)).not.toBeNull());
    await scrollerStill(scroller);
    const read = [readLine(scroller)];
    for (let frame = 0; frame < 600 && read.at(-1) !== 0; frame += 1) {
      scroller.scrollTop -= 30;
      await new Promise(requestAnimationFrame);
      read.push(readLine(scroller));
    }
    expect(read.at(-1)).toBe(0);
    expect(read).toEqual([...read].sort((a, b) => b - a));
    await scrollerStill(scroller);
    expect(scroller.scrollHeight).toBeGreaterThanOrEqual(
      PAGING_LINE_COUNT * LOG_ROW_HEIGHT,
    );
  },
};

/** The gaps between the position thumb and the ends of its track. */
function positionGaps(canvasElement: HTMLElement) {
  const track = canvasElement.querySelector("[data-log-position]");
  const thumb = track?.firstElementChild;
  if (!track || !thumb) throw new Error("log position not found");
  const outer = track.getBoundingClientRect();
  const inner = thumb.getBoundingClientRect();
  return { above: inner.top - outer.top, below: outer.bottom - inner.bottom };
}

/** The thumb shows the place in the whole log, not in the loaded lines. */
export const PositionInLog: Story = {
  args: { initialLog: pagingLog, api: pagingApi },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const scroller = logScroller(canvasElement);
    const last = PAGING_SIZE - PAGING_LINE_BYTES;
    await waitFor(() => expect(lineTop(scroller, last)).not.toBeNull());
    await scrollerStill(scroller);
    expect(positionGaps(canvasElement).below).toBeLessThanOrEqual(1);
    expect(positionGaps(canvasElement).above).toBeGreaterThan(50);

    await userEvent.click(canvas.getByRole("button", { name: "Start" }));
    await waitFor(() => expect(lineTop(scroller, 0)).not.toBeNull());
    await scrollerStill(scroller);
    expect(positionGaps(canvasElement).above).toBeLessThanOrEqual(1);
    expect(positionGaps(canvasElement).below).toBeGreaterThan(50);
  },
};

export const PhonePositionInLog: Story = {
  args: { ...phone, ...PositionInLog.args },
  play: PositionInLog.play,
};

/** The next page shows a spinner above the lines and changes nothing else. */
export const QuietEdgeLoad: Story = {
  args: { initialLog: pagingLog, api: apiWith({ readLogPage: slowRead }) },
  beforeEach: () => {
    slowReplies.length = 0;
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const scroller = logScroller(canvasElement);
    const span = PAGING_PAGE_SIZE * PAGING_LINE_BYTES;
    const first = PAGING_SIZE - span;
    await waitFor(() =>
      expect(lineTop(scroller, PAGING_SIZE - PAGING_LINE_BYTES)).not.toBeNull(),
    );
    await scrollerStill(scroller);
    scroller.scrollTop = 0;
    await waitFor(() => expect(slowReplies).toHaveLength(1));
    await scrollerStill(scroller);

    const spinner = within(scroller).getByLabelText("Loading logs.");
    const top = lineTop(scroller, first) ?? Number.NaN;
    expect(spinner.getBoundingClientRect().bottom).toBeLessThanOrEqual(
      scroller.getBoundingClientRect().top + top,
    );
    expect(canvas.queryByText(/Scanned/)).toBeNull();
    expect(canvas.queryByRole("button", { name: "Stop" })).toBeNull();
    for (const name of ["Start", "End", "Select lines"]) {
      expect(canvas.getByRole("button", { name })).not.toHaveAttribute(
        "aria-disabled",
        "true",
      );
    }

    slowReplies[0]?.(
      pagingPage({
        logId: pagingLog.id,
        fromEnd: false,
        cursor: first,
        direction: "backward",
        limit: 200,
        filter: NO_FILTER,
      }),
    );
    await waitFor(() => expect(scroller).toHaveAttribute("aria-busy", "false"));
    await scrollerStill(scroller);
    expect(within(scroller).queryByLabelText("Loading logs.")).toBeNull();
    expect(
      Math.abs((lineTop(scroller, first) ?? Number.NaN) - top),
    ).toBeLessThanOrEqual(1);
  },
};

export const PhoneQuietEdgeLoad: Story = {
  args: { ...phone, ...QuietEdgeLoad.args },
  beforeEach: QuietEdgeLoad.beforeEach,
  play: QuietEdgeLoad.play,
};

/** A scroll step longer than a screen still lands on lines already drawn. */
export const DrawnAhead: Story = {
  args: { initialLog: denseLog, api: denseApi },
  play: async ({ canvasElement }) => {
    const scroller = logScroller(canvasElement);
    await waitFor(() =>
      expect(lineTop(scroller, DENSE_SIZE - DENSE_LINE_BYTES)).not.toBeNull(),
    );
    await scrollerStill(scroller);
    scroller.scrollTop -= 45 * LOG_ROW_HEIGHT;
    const view = scroller.getBoundingClientRect();
    const rows = [...scroller.querySelectorAll("[data-log-offset]")].map(
      (row) => row.getBoundingClientRect(),
    );
    expect(rows[0]?.top).toBeLessThanOrEqual(view.top + LOG_HEADER_HEIGHT);
    expect(rows.at(-1)?.bottom).toBeGreaterThanOrEqual(view.bottom);
    expect(
      scroller.parentElement?.querySelector('.scrollbar[data-axis="y"]'),
    ).toBeNull();
  },
};

export const PhoneDrawnAhead: Story = {
  args: { ...phone, ...DrawnAhead.args },
  play: DrawnAhead.play,
};

/** Stop keeps the cursor, so the scan can go on without starting over. */
export const StopAndContinue: Story = {
  args: { initialLog: currentRun, api: scanningApi },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByText("Cadmus started with ID test");
    await userEvent.click(await canvas.findByRole("button", { name: "Stop" }));
    await userEvent.click(
      await canvas.findByRole("button", { name: "Continue" }),
    );
    expect(await canvas.findByRole("button", { name: "Stop" })).toBeVisible();
    expect(canvas.queryByRole("button", { name: "Continue" })).toBeNull();
    expect(scanningRead).toHaveBeenCalledTimes(3);
    expect(scanningRead.mock.lastCall?.[1]).toMatchObject({
      fromEnd: false,
      cursor: 200,
      direction: "backward",
    });
    expect(canvas.getByText("Cadmus started with ID test")).toBeVisible();
    await userEvent.click(canvas.getByRole("button", { name: "Stop" }));
  },
};

/** Answers every read but the second jump to the end, which hangs. */
const stalledJump = fn(
  async (_token: string, request: LogReadRequest): Promise<LogPage> => {
    const jumps = stalledJump.mock.calls.filter(([, read]) => read.fromEnd);
    return request.fromEnd && jumps.length === 2
      ? new Promise(() => {})
      : pagingPage(request);
  },
);

/** A jump stopped before its first lines starts over at the end of the log. */
export const ContinueStoppedJump: Story = {
  args: { initialLog: pagingLog, api: apiWith({ readLogPage: stalledJump }) },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const scroller = logScroller(canvasElement);
    const last = PAGING_SIZE - PAGING_LINE_BYTES;
    await waitFor(() => expect(lineTop(scroller, last)).not.toBeNull());
    await scrollerStill(scroller);

    await userEvent.click(canvas.getByRole("button", { name: "End" }));
    await userEvent.click(await canvas.findByRole("button", { name: "Stop" }));
    await userEvent.click(
      await canvas.findByRole("button", { name: "Continue" }),
    );
    await waitFor(() => expect(stalledJump).toHaveBeenCalledTimes(3));
    expect(stalledJump.mock.lastCall?.[1]).toMatchObject({
      fromEnd: true,
      direction: "backward",
    });
    await waitFor(() =>
      expect(canvas.queryByRole("button", { name: "Stop" })).toBeNull(),
    );
    expect(canvas.queryByRole("button", { name: "Continue" })).toBeNull();
  },
};

/** Fills part of a page at the end of the log and leaves the rest hanging. */
const partialJumpRead = fn(
  async (_token: string, request: LogReadRequest): Promise<LogPage> => {
    if (!request.fromEnd) {
      return new Promise((resolve) => slowReplies.push(resolve));
    }
    const page = pagingPage(request);
    return { ...page, scannedTo: page.start, partial: true };
  },
);

/** A jump that Continue finishes still says when the log was read. */
export const ContinuePartialJump: Story = {
  args: {
    initialLog: { ...pagingLog, current: true },
    api: apiWith({ readLogPage: partialJumpRead }),
  },
  beforeEach: () => {
    slowReplies.length = 0;
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await waitFor(() => expect(slowReplies).toHaveLength(1));
    await userEvent.click(await canvas.findByRole("button", { name: "Stop" }));
    await userEvent.click(
      await canvas.findByRole("button", { name: "Continue" }),
    );
    await waitFor(() => expect(slowReplies).toHaveLength(2));
    slowReplies[1]?.(
      pagingPage({
        logId: pagingLog.id,
        fromEnd: false,
        cursor: PAGING_SIZE - PAGING_PAGE_SIZE * PAGING_LINE_BYTES,
        direction: "backward",
        limit: 200,
        filter: NO_FILTER,
      }),
    );
    await waitFor(() =>
      expect(canvas.queryByRole("button", { name: "Stop" })).toBeNull(),
    );
    expect(
      await canvas.findByText(/Snapshot taken at \d\d:\d\d:\d\d/),
    ).toBeVisible();
  },
};

/** A scan stopped before any match still shows the end once it finds some. */
export const ContinueEmptyScan: Story = {
  args: {
    initialLog: pagingLog,
    api: apiWith({
      readLogPage: async (_token, request) =>
        request.fromEnd
          ? {
              ...pagingPage(request),
              lines: [],
              scannedTo: PAGING_SIZE / 2,
              partial: true,
            }
          : new Promise((resolve) => slowReplies.push(resolve)),
    }),
  },
  beforeEach: () => {
    slowReplies.length = 0;
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const scroller = logScroller(canvasElement);
    await waitFor(() => expect(slowReplies).toHaveLength(1));
    await userEvent.click(await canvas.findByRole("button", { name: "Stop" }));
    await userEvent.click(
      await canvas.findByRole("button", { name: "Continue" }),
    );
    await waitFor(() => expect(slowReplies).toHaveLength(2));
    slowReplies[1]?.(
      pagingPage({
        logId: pagingLog.id,
        fromEnd: false,
        cursor: PAGING_SIZE / 2,
        direction: "backward",
        limit: 200,
        filter: NO_FILTER,
      }),
    );
    await waitFor(() =>
      expect(
        lineTop(scroller, PAGING_SIZE / 2 - PAGING_LINE_BYTES),
      ).not.toBeNull(),
    );
    await scrollerStill(scroller);
    expect(scroller.scrollTop).toBeGreaterThan(0);
    expect(
      scroller.scrollHeight - scroller.clientHeight - scroller.scrollTop,
    ).toBeLessThanOrEqual(1);
  },
};

/** A stopped jump no longer pulls the reader to the end of the log. */
export const ScrollAfterStoppedJump: Story = {
  args: ContinueStoppedJump.args,
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const scroller = logScroller(canvasElement);
    const last = PAGING_SIZE - PAGING_LINE_BYTES;
    const first = PAGING_SIZE - PAGING_PAGE_SIZE * PAGING_LINE_BYTES;
    await waitFor(() => expect(lineTop(scroller, last)).not.toBeNull());
    await scrollerStill(scroller);

    await userEvent.click(canvas.getByRole("button", { name: "End" }));
    await userEvent.click(await canvas.findByRole("button", { name: "Stop" }));
    scroller.scrollTop = 0;
    await waitFor(() => expect(lineTop(scroller, first)).not.toBeNull());
    const before = lineTop(scroller, first) ?? Number.NaN;
    await waitFor(() => expect(stalledJump).toHaveBeenCalledTimes(3));
    await scrollerStill(scroller);
    expect(
      Math.abs((lineTop(scroller, first) ?? Number.NaN) - before),
    ).toBeLessThanOrEqual(1);
  },
};

/**
 * Starts a scan for older lines, lets the reader move, then answers that there
 * is nothing older and expects the line being read to stay where it is.
 */
async function expectEmptyScanInPlace(scroller: HTMLElement, move: () => void) {
  const first = PAGING_SIZE - PAGING_PAGE_SIZE * PAGING_LINE_BYTES;
  await waitFor(() =>
    expect(lineTop(scroller, PAGING_SIZE - PAGING_LINE_BYTES)).not.toBeNull(),
  );
  await scrollerStill(scroller);
  scroller.scrollTop -= 100;
  await waitFor(() => expect(slowReplies).toHaveLength(1));
  await scrollerStill(scroller);
  move();
  await scrollerStill(scroller);

  const read = readLine(scroller);
  const top = lineTop(scroller, read) ?? Number.NaN;
  const height = scroller.scrollHeight;
  slowReplies[0]?.({
    lines: [],
    start: 0,
    end: first,
    scannedTo: 0,
    size: PAGING_SIZE,
    partial: false,
  });
  await waitFor(() => expect(scroller).toHaveAttribute("aria-busy", "false"));
  await scrollerStill(scroller);
  expect(scroller.scrollHeight).toBe(height - LOG_EDGE_HEIGHT);
  expect(
    Math.abs((lineTop(scroller, read) ?? Number.NaN) - top),
  ).toBeLessThanOrEqual(1);
}

/** A last scan that finds nothing takes the edge row and moves no line. */
export const OlderScanFindsNothing: Story = {
  args: { initialLog: pagingLog, api: apiWith({ readLogPage: slowRead }) },
  beforeEach: () => {
    slowReplies.length = 0;
  },
  play: async ({ canvasElement }) => {
    await expectEmptyScanInPlace(logScroller(canvasElement), () => {});
  },
};

/** The same at the end of the list, where the browser moves the list itself. */
export const OlderScanFindsNothingAtEnd: Story = {
  args: OlderScanFindsNothing.args,
  beforeEach: OlderScanFindsNothing.beforeEach,
  play: async ({ canvasElement }) => {
    const scroller = logScroller(canvasElement);
    await expectEmptyScanInPlace(scroller, () => {
      scroller.scrollTop = scroller.scrollHeight;
    });
  },
};

const TALL_ROW = 60;

const tallFields = Object.fromEntries(
  Array.from({ length: 60 }, (_, index) => [`field${index}`, `value ${index}`]),
);

/** Lines of uneven length, one of them with more fields than a screen holds. */
const tallPage: LogPage = {
  ...densePage,
  lines: denseLines.map((line, index) => ({
    ...line,
    text: JSON.stringify({
      timestamp: DENSE_TIMESTAMP,
      level: "INFO",
      fields: {
        message: "word ".repeat((index % 6) * 30 + 1),
        ...(index === TALL_ROW ? tallFields : {}),
      },
      target: "cadmus_core::dense",
    }),
  })),
};

/** A change of width keeps the place inside a row taller than the screen. */
export const ResizeKeepsPlaceInTallRow: Story = {
  args: {
    initialLog: denseLog,
    api: apiWith({ readLogPage: async () => tallPage }),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const scroller = logScroller(canvasElement);
    const offset = TALL_ROW * DENSE_LINE_BYTES;
    await userEvent.click(
      await canvas.findByRole("button", { name: "Wrap lines" }),
    );
    await waitFor(() => expect(lineTop(scroller, offset)).not.toBeNull());
    await scrollerStill(scroller);
    scroller.scrollTop +=
      (lineTop(scroller, offset) ?? Number.NaN) - LOG_HEADER_HEIGHT;
    await scrollerStill(scroller);
    const row = () => {
      const found = scroller.querySelector(`[data-log-offset="${offset}"]`);
      if (!(found instanceof HTMLElement)) throw new Error("row not found");
      return found;
    };
    await userEvent.click(
      within(row()).getByRole("button", { name: "Show details" }),
    );
    await scrollerStill(scroller);
    scroller.scrollTop += scroller.clientHeight / 2;
    await scrollerStill(scroller);
    expect(row().getBoundingClientRect().height).toBeGreaterThan(
      scroller.clientHeight,
    );
    const before = lineTop(scroller, offset) ?? Number.NaN;

    const viewer = scroller.parentElement;
    if (!viewer) throw new Error("viewer not found");
    const width = scroller.clientWidth;
    viewer.style.width = "1000px";
    await waitFor(() => expect(scroller.clientWidth).toBeLessThan(width));
    await scrollerStill(scroller);
    expect(
      Math.abs((lineTop(scroller, offset) ?? Number.NaN) - before),
    ).toBeLessThanOrEqual(1);
  },
};

/** Switching wrapping off keeps the line being read where it was. */
export const WrapKeepsPlace: Story = {
  args: { initialLog: pagingLog, api: pagingApi },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const scroller = logScroller(canvasElement);
    await userEvent.click(
      await canvas.findByRole("button", { name: "Wrap lines" }),
    );
    await scrollerStill(scroller);
    await userEvent.click(canvas.getByRole("button", { name: "End" }));
    await waitFor(() =>
      expect(lineTop(scroller, PAGING_SIZE - PAGING_LINE_BYTES)).not.toBeNull(),
    );
    await scrollerStill(scroller);
    for (let step = 0; step < 4; step += 1) {
      scroller.scrollTop -= 60;
      await scrollerStill(scroller);
    }
    const top = () =>
      [...scroller.querySelectorAll<HTMLElement>("[data-log-offset]")]
        .map((row) => Number(row.dataset.logOffset))
        .find((offset) => (lineTop(scroller, offset) ?? -1) >= 0);
    const read = top() ?? Number.NaN;
    await userEvent.click(canvas.getByRole("button", { name: "Wrap lines" }));
    await scrollerStill(scroller);
    const after = lineTop(scroller, read) ?? Number.NaN;
    expect(after).toBeGreaterThanOrEqual(0);
    expect(after).toBeLessThan(scroller.clientHeight);
  },
};

const lateReplies: ((page: LogPage) => void)[] = [];
const lateRead = fn(
  async (
    _token: string,
    request: LogReadRequest,
    _signal?: AbortSignal,
  ): Promise<LogPage> =>
    request.filter.text === "wifi" && request.filter.fields.length === 0
      ? new Promise((resolve) => lateReplies.push(resolve))
      : filterPage(fullPage, request.filter),
);

/** A filter change cancels the running load, whose late reply is dropped. */
export const FilterDuringLoad: Story = {
  args: { initialLog: currentRun, api: apiWith({ readLogPage: lateRead }) },
  beforeEach: () => {
    lateReplies.length = 0;
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByText("slow import");

    await submitQuery(canvasElement, "wifi");
    await waitFor(() => expect(lateReplies).toHaveLength(1));
    const first = lateRead.mock.lastCall?.[2];
    expect(first?.aborted).toBe(false);
    expect(canvas.getByRole("button", { name: "Stop" })).toBeVisible();
    expect(canvas.getByRole("button", { name: "Refresh" })).toBeDisabled();

    await submitQuery(canvasElement, "attempt=3");
    await waitFor(() => expect(first?.aborted).toBe(true));
    await waitFor(() =>
      expect(lateRead.mock.lastCall?.[1].filter).toMatchObject({
        text: "wifi",
        fields: [{ key: "attempt", match: "is", value: "3" }],
      }),
    );
    const shown = () =>
      [...canvasElement.querySelectorAll("[data-log-offset]")].map((row) =>
        row.getAttribute("data-log-offset"),
      );
    await waitFor(() => expect(shown()).toEqual(["400"]));

    lateReplies[0]?.(fullPage);
    await scrollerStill(logScroller(canvasElement));
    expect(shown()).toEqual(["400"]);
    expect(canvas.queryByRole("button", { name: "Stop" })).toBeNull();
  },
};

function searchInput(canvasElement: HTMLElement): HTMLInputElement {
  const input = within(canvasElement).getByRole("combobox", { name: "Search" });
  if (!(input instanceof HTMLInputElement)) {
    throw new Error("search input not found");
  }
  return input;
}

async function submitQuery(canvasElement: HTMLElement, query: string) {
  const input = searchInput(canvasElement);
  await userEvent.clear(input);
  await userEvent.type(input, query);
  await userEvent.keyboard("{Enter}");
}

const filtersSpy = fn(async (_token: string, request: LogReadRequest) =>
  filterPage(fullPage, request.filter),
);
const filtersApi = apiWith({ readLogPage: filtersSpy });

/** The names on the loaded lines work before a summary, or without one. */
export const SearchWithoutSummary: Story = {
  args: {
    initialLog: currentRun,
    api: apiWith({ readLogPage: filtersSpy, summarizeLog: summaryErrorSpy }),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByText("slow import");
    await submitQuery(canvasElement, "path=/mnt/onboard/Books/X.epub");
    await waitFor(() =>
      expect(filtersSpy.mock.lastCall?.[1].filter).toMatchObject({
        text: "",
        fields: [
          { key: "path", match: "is", value: "/mnt/onboard/Books/X.epub" },
        ],
      }),
    );
    await submitQuery(canvasElement, "target=cadmus_core");
    await waitFor(() =>
      expect(filtersSpy.mock.lastCall?.[1].filter).toMatchObject({
        text: "",
        targets: ["cadmus_core"],
      }),
    );
  },
};

export const Filters: Story = {
  args: { initialLog: currentRun, api: filtersApi },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByText("Cadmus started with ID test", undefined, {
      timeout: 5000,
    });
    const lastFilter = () => filtersSpy.mock.lastCall?.[1].filter;

    await submitQuery(canvasElement, "wifi");
    await waitFor(() => expect(lastFilter()).toMatchObject({ text: "wifi" }));
    expect(screen.getByText('"wifi"')).toBeVisible();

    await submitQuery(canvasElement, "level=warn");
    await waitFor(() =>
      expect(lastFilter()).toMatchObject({ text: "wifi", levels: ["warn"] }),
    );
    expect(canvas.getByRole("button", { name: /^warn\s*40$/ })).toHaveAttribute(
      "aria-pressed",
      "true",
    );

    await userEvent.click(canvas.getByRole("button", { name: /^error\s*3$/ }));
    await waitFor(() =>
      expect(lastFilter()).toMatchObject({
        levels: ["warn", "error"],
      }),
    );
    expect(canvas.getByRole("button", { name: /^error\s*3$/ })).toHaveAttribute(
      "aria-pressed",
      "true",
    );

    await submitQuery(canvasElement, "target=cadmus_core::*");
    await waitFor(() =>
      expect(lastFilter()).toMatchObject({ targets: ["cadmus_core"] }),
    );
    expect(screen.getByText("target = cadmus_core")).toBeVisible();

    await submitQuery(canvasElement, "target!=xml5ever");
    await waitFor(() =>
      expect(lastFilter()).toMatchObject({ hiddenTargets: ["xml5ever"] }),
    );
    expect(screen.getByText("target ≠ xml5ever")).toBeVisible();

    await submitQuery(canvasElement, "path=/mnt/onboard/Books/X.epub");
    await waitFor(() =>
      expect(lastFilter()).toMatchObject({
        fields: [
          { key: "path", match: "is", value: "/mnt/onboard/Books/X.epub" },
        ],
      }),
    );
    expect(screen.getByText("path = /mnt/onboard/Books/X.epub")).toBeVisible();

    await submitQuery(canvasElement, "path!=/mnt/onboard/Books/Y.epub");
    await waitFor(() =>
      expect(lastFilter()).toMatchObject({
        fields: [
          { key: "path", match: "is", value: "/mnt/onboard/Books/X.epub" },
          { key: "path", match: "isNot", value: "/mnt/onboard/Books/Y.epub" },
        ],
      }),
    );
    expect(screen.getByText("path ≠ /mnt/onboard/Books/Y.epub")).toBeVisible();

    const input = searchInput(canvasElement);
    await userEvent.clear(input);
    await userEvent.type(input, "path=");
    const present = await screen.findByRole("option", {
      name: /Any line with path/,
    });
    await userEvent.click(present);
    await waitFor(() =>
      expect(lastFilter()).toMatchObject({
        fields: [
          { key: "path", match: "isNot", value: "/mnt/onboard/Books/Y.epub" },
          { key: "path", match: "present", value: "" },
        ],
      }),
    );
    expect(screen.getByText("Any line with path")).toBeVisible();

    const removeButtons = screen.getAllByRole("button", { name: /^Remove / });
    const middle = removeButtons[Math.floor(removeButtons.length / 2)];
    const middleLabel = middle?.getAttribute("aria-label");
    if (!middle || !middleLabel) {
      throw new Error("chip remove button not found");
    }
    const before = removeButtons.length;
    await userEvent.click(middle);
    await waitFor(() =>
      expect(screen.queryByRole("button", { name: middleLabel })).toBeNull(),
    );
    const remaining = screen.getAllByRole("button", { name: /^Remove / });
    expect(remaining).toHaveLength(before - 1);
    for (const button of removeButtons) {
      if (button === middle) continue;
      const name = button.getAttribute("aria-label");
      if (name) expect(screen.getByRole("button", { name })).toBeVisible();
    }
    await waitFor(() =>
      expect(lastFilter()).toMatchObject({ hiddenTargets: [] }),
    );
  },
};

const suggestionsSpy = fn(async (_token: string, request: LogReadRequest) =>
  filterPage(fullPage, request.filter),
);
const suggestionsApi = apiWith({ readLogPage: suggestionsSpy });

export const SearchSuggestions: Story = {
  args: { initialLog: currentRun, api: suggestionsApi },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByText("Cadmus started with ID test", undefined, {
      timeout: 5000,
    });
    const input = searchInput(canvasElement);
    const initialCalls = suggestionsSpy.mock.calls.length;

    await userEvent.type(input, "att");
    await userEvent.keyboard("{Tab}");
    expect(input).toHaveValue("attempt=");
    const valueOption = await screen.findByRole("option", {
      name: /attempt = 3/,
    });
    expect(valueOption).toHaveTextContent("1 line");
    expect(suggestionsSpy.mock.calls.length).toBe(initialCalls);

    await userEvent.keyboard("{Escape}");
    await waitFor(() => expect(screen.queryByRole("option")).toBeNull());
    expect(input).toHaveValue("attempt=");
    expect(suggestionsSpy.mock.calls.length).toBe(initialCalls);

    await userEvent.click(canvas.getByText(currentRun.name));
    expect(input).toHaveValue("attempt=");
    expect(suggestionsSpy.mock.calls.length).toBe(initialCalls);

    await submitQuery(canvasElement, "path=/tmp/unknown.epub");
    await waitFor(() =>
      expect(suggestionsSpy.mock.lastCall?.[1].filter).toMatchObject({
        fields: [{ key: "path", match: "is", value: "/tmp/unknown.epub" }],
      }),
    );

    await userEvent.clear(input);
    await userEvent.type(input, "a=b");
    const offered = await screen.findAllByRole("option");
    expect(offered).toHaveLength(2);
    expect(offered[0]).toHaveTextContent('Search text "a=b"');
    expect(offered[1]).toHaveTextContent("a = b");
    await userEvent.keyboard("{Enter}");
    await waitFor(() =>
      expect(suggestionsSpy.mock.lastCall?.[1].filter).toMatchObject({
        text: "a=b",
      }),
    );
  },
};

const launcherPage: LogPage = {
  lines: [
    {
      offset: 0,
      text: "cadmus.sh: launcher output that is not JSON",
      cutFrom: 0,
    },
  ],
  start: 0,
  end: 100,
  scannedTo: 0,
  size: 100,
  partial: false,
};

const launcherSpy = fn(async (_token: string, request: LogReadRequest) =>
  filterPage(launcherPage, request.filter),
);
const launcherApi = apiWith({ readLogPage: launcherSpy });

export const LauncherSearch: Story = {
  args: { initialLog: launcherLog, api: launcherApi },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByText(
      "cadmus.sh: launcher output that is not JSON",
      undefined,
      { timeout: 5000 },
    );
    expect(canvas.queryByRole("button", { name: "Levels" })).toBeNull();
    for (const level of [
      /^trace\s/,
      /^debug\s/,
      /^info\s/,
      /^warn\s/,
      /^error\s/,
    ]) {
      expect(canvas.queryByRole("button", { name: level })).toBeNull();
    }
    const input = searchInput(canvasElement);
    await submitQuery(canvasElement, "launcher");
    await waitFor(() =>
      expect(launcherSpy.mock.lastCall?.[1].filter).toMatchObject({
        text: "launcher",
      }),
    );
    expect(input).toHaveValue("");
    expect(screen.getByText('"launcher"')).toBeVisible();
  },
};

const detailsSpy = fn(async (_token: string, request: LogReadRequest) =>
  filterPage(fullPage, request.filter),
);
const detailsApi = apiWith({ readLogPage: detailsSpy });

export const DetailsFilters: Story = {
  args: { initialLog: currentRun, api: detailsApi },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const message = await canvas.findByText("slow import", undefined, {
      timeout: 5000,
    });
    const firstRow = rowOf(message);
    await userEvent.click(
      within(firstRow).getByRole("button", { name: "Show details" }),
    );
    const firstDetails = within(detailsOf(firstRow));
    await userEvent.click(
      firstDetails.getByRole("button", { name: /^Hide path = / }),
    );
    await waitFor(() =>
      expect(detailsSpy.mock.lastCall?.[1].filter).toMatchObject({
        fields: [
          {
            key: "path",
            match: "isNot",
            value: "/mnt/onboard/Books/X.epub",
          },
        ],
      }),
    );

    const secondMessage = await canvas.findByText(
      "Wi-Fi state changed to connected",
      undefined,
      { timeout: 5000 },
    );
    const secondRow = rowOf(secondMessage);
    await userEvent.click(
      within(secondRow).getByRole("button", { name: "Show details" }),
    );
    const secondDetails = within(detailsOf(secondRow));
    await userEvent.click(
      secondDetails.getByRole("button", { name: "attempt" }),
    );
    await userEvent.click(
      await screen.findByRole("menuitem", { name: "Only attempt = 3" }),
    );
    await waitFor(() =>
      expect(detailsSpy.mock.lastCall?.[1].filter).toMatchObject({
        fields: [
          {
            key: "path",
            match: "isNot",
            value: "/mnt/onboard/Books/X.epub",
          },
          { key: "attempt", match: "is", value: "3" },
        ],
      }),
    );
  },
};

const hiddenMatchSpy = fn(async (_token: string, request: LogReadRequest) =>
  filterPage(fullPage, request.filter),
);
const hiddenMatchApi = apiWith({ readLogPage: hiddenMatchSpy });

export const HiddenMatch: Story = {
  args: { initialLog: currentRun, api: hiddenMatchApi },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByText("slow import", undefined, { timeout: 5000 });
    const importRow = () =>
      canvasElement.querySelector('[data-log-offset="300"]');

    await submitQuery(canvasElement, "onboard");
    await waitFor(() => {
      expect(importRow()).toHaveTextContent("path=/mnt/onboard/Books/X.epub");
      expect(
        importRow()?.querySelector("mark")?.textContent?.toLowerCase(),
      ).toBe("onboard");
    });

    await submitQuery(canvasElement, "import");
    await waitFor(() => {
      expect(importRow()).not.toHaveTextContent("path=");
      expect(importRow()?.querySelector("mark")?.textContent).toBe("import");
    });

    await chooseColumnFromMenu(canvasElement, "path");
    await submitQuery(canvasElement, "onboard");
    await waitFor(() => expect(headerTexts(canvasElement)).toContain("path"));
    await waitFor(() => {
      expect(importRow()).not.toHaveTextContent("path=");
      expect(
        importRow()?.querySelector("mark")?.textContent?.toLowerCase(),
      ).toBe("onboard");
    });
  },
};

const phoneFiltersSpy = fn(async (_token: string, request: LogReadRequest) =>
  filterPage(fullPage, request.filter),
);
const phoneFiltersApi = apiWith({ readLogPage: phoneFiltersSpy });

export const PhoneFilters: Story = {
  args: { ...phone, initialLog: currentRun, api: phoneFiltersApi },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByText("Cadmus started with ID test", undefined, {
      timeout: 5000,
    });
    const lastFilter = () => phoneFiltersSpy.mock.lastCall?.[1].filter;

    await submitQuery(canvasElement, "wifi");
    await waitFor(() => expect(lastFilter()).toMatchObject({ text: "wifi" }));
    expect(screen.getByText('"wifi"')).toBeVisible();

    await userEvent.click(canvas.getByRole("button", { name: "Levels" }));
    await userEvent.click(
      await screen.findByRole("menuitemcheckbox", { name: /error \(3\)/ }),
    );
    await waitFor(() =>
      expect(lastFilter()).toMatchObject({
        text: "wifi",
        levels: ["error"],
      }),
    );
    expect(canvas.getByRole("button", { name: "1 level" })).toBeVisible();

    await submitQuery(canvasElement, "path=/mnt/onboard/Books/X.epub");
    await waitFor(() =>
      expect(lastFilter()).toMatchObject({
        fields: [
          { key: "path", match: "is", value: "/mnt/onboard/Books/X.epub" },
        ],
      }),
    );
    await submitQuery(canvasElement, "-target=xml5ever");
    await waitFor(() =>
      expect(lastFilter()).toMatchObject({
        hiddenTargets: ["xml5ever"],
      }),
    );

    const removeButtons = screen.getAllByRole("button", { name: /^Remove / });
    expect(removeButtons.length).toBeGreaterThanOrEqual(3);
    const tops = new Set(
      removeButtons.map((button) =>
        Math.round(
          (button.parentElement?.getBoundingClientRect().top ?? 0) * 10,
        ),
      ),
    );
    expect(tops.size).toBeGreaterThan(1);
  },
};
