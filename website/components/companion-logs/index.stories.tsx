import type { Meta, StoryObj } from "@storybook/nextjs-vite";
import { expect, fn, userEvent, waitFor, within } from "storybook/test";
import type {
  LogDownloadEvent,
  LogFile,
  LogLine,
  LogPage,
  LogReadRequest,
  LogSummary,
} from "@/lib/companion";
import { settle } from "@/lib/story-test";
import { CompanionLogs, type CompanionLogsApi } from "./index";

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

const scanningPage: LogPage = {
  ...fullPage,
  lines: fullPage.lines.slice(0, 2),
  start: 200,
  end: 400,
  scannedTo: 200,
  partial: true,
};

const scanningApi = apiWith({
  readLogPage: async (_token: string, request: LogReadRequest) =>
    request.cursor === 200 ? new Promise<LogPage>(() => {}) : scanningPage,
});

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

const meta: Meta<typeof CompanionLogs> = {
  title: "Companion/Logs/Page",
  component: CompanionLogs,
  args: { token: "123456", api: apiWith({}) },
};

export default meta;
type Story = StoryObj<typeof CompanionLogs>;

const listSpy = fn(async () => [currentRun, olderRun, launcherLog]);

export const List: Story = {
  args: { api: apiWith({ listLogs: listSpy }) },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await canvas.findByRole("checkbox", { name: currentRun.name });
    expect(listSpy).toHaveBeenCalledTimes(1);
    expect(canvas.getByText("0 selected")).toBeVisible();
    expect(canvas.getByRole("button", { name: "Download" })).toBeDisabled();
    expect(canvas.getByRole("button", { name: "Refresh" })).toBeEnabled();

    for (const log of [currentRun, olderRun, launcherLog]) {
      expect(canvas.getByRole("checkbox", { name: log.name })).toBeVisible();
      expect(
        canvas.getByRole("button", { name: `Open ${log.name}` }),
      ).toBeVisible();
    }

    await userEvent.click(
      canvas.getByRole("checkbox", { name: olderRun.name }),
    );
    expect(canvas.getByText("1 selected")).toBeVisible();
    expect(canvas.getByRole("button", { name: "Download" })).toBeEnabled();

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
    expect(canvas.getByText("1 selected")).toBeVisible();
    expect(canvas.getByRole("button", { name: "Download" })).toBeEnabled();

    await userEvent.click(canvas.getByRole("button", { name: "Refresh" }));
    await waitFor(() => expect(listSpy).toHaveBeenCalledTimes(2));
    expect(
      await canvas.findByRole("checkbox", { name: currentRun.name }),
    ).toBeVisible();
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
    expect(canvas.getByText("2 selected")).toBeVisible();
    expect(canvas.getByRole("button", { name: "Download" })).toBeEnabled();

    await userEvent.click(older);
    expect(canvas.getByText("1 selected")).toBeVisible();
    expect(older).not.toBeChecked();
    await userEvent.click(launcher);
    expect(canvas.getByText("0 selected")).toBeVisible();
    expect(launcher).not.toBeChecked();
    expect(canvas.getByRole("button", { name: "Download" })).toBeDisabled();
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
    expect(canvas.getByRole("button", { name: "Start" })).toBeVisible();
    expect(canvas.getByRole("button", { name: "End" })).toBeVisible();
    expect(canvas.getByRole("button", { name: "Refresh" })).toBeVisible();
    for (const level of ["TRACE", "DEBUG", "INFO", "WARN", "ERROR"]) {
      expect(canvas.getByRole("button", { name: level })).toBeVisible();
    }
    expect(canvas.getByRole("textbox", { name: "Search text" })).toBeVisible();

    expect(
      await canvas.findByText("Cadmus started with ID test", undefined, {
        timeout: 5000,
      }),
    ).toBeVisible();
    expect(
      canvas.getByText("cadmus.sh: launcher output that is not JSON"),
    ).toBeVisible();
    expect(await canvas.findByText(/4283 lines/)).toBeVisible();
    expect(
      await canvas.findByText(/Snapshot taken at \d\d:\d\d:\d\d/),
    ).toBeVisible();

    const entries = await canvas.findAllByRole(
      "button",
      { name: /Show entry/ },
      { timeout: 5000 },
    );
    expect(entries).toHaveLength(4);
    expect(
      canvas.getByRole("button", { name: "Load older lines" }),
    ).toBeDisabled();
    expect(
      canvas.getByRole("button", { name: "Load newer lines" }),
    ).toBeDisabled();

    await userEvent.click(canvas.getByRole("button", { name: "Back" }));
    await waitFor(() =>
      expect(canvas.queryByRole("button", { name: "Back" })).toBeNull(),
    );
    expect(
      await canvas.findByRole("checkbox", { name: currentRun.name }),
    ).toBeVisible();
    expect(canvas.getByText("0 selected")).toBeVisible();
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
    const search = canvas.getByRole("textbox", { name: "Search text" });
    expect(search).toBeDisabled();
    expect(canvas.getByRole("button", { name: "TRACE" })).toBeDisabled();
    const select = canvas.getByRole("button", { name: "Select lines" });
    expect(select).toBeDisabled();

    expect(
      await canvas.findByText("Cadmus started with ID test", undefined, {
        timeout: 5000,
      }),
    ).toBeVisible();

    await userEvent.click(stop);
    await waitFor(() => expect(canvas.queryByText(/Scanned/)).toBeNull());
    expect(canvas.queryByRole("button", { name: "Stop" })).toBeNull();
    await waitFor(() => expect(select).toBeEnabled());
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
      await canvas.findByText(/Snapshot taken at \d\d:\d\d:\d\d/),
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
    const row = message.closest("[data-log-offset]") as HTMLElement | null;
    expect(row).not.toBeNull();
    if (!row) return;
    const rowScope = within(row);
    expect(rowScope.getByText("Line cut, 90 KB")).toBeVisible();
    const show = rowScope.getByRole("button", { name: /Show entry/ });
    await userEvent.click(show);
    expect(show).toHaveAttribute("aria-expanded", "true");
    expect(rowScope.getByRole("button", { name: /Hide entry/ })).toBeVisible();
    expect(row.querySelector("pre")?.textContent).toContain(
      "a line too long to send whole",
    );
    expect(rowScope.getAllByText("Line cut, 90 KB")).toHaveLength(2);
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

export const ViewerExpanded: Story = {
  args: { initialLog: currentRun },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const [entry] = await canvas.findAllByRole(
      "button",
      { name: /Show entry/ },
      { timeout: 5000 },
    );
    await userEvent.click(entry);
    expect(entry).toHaveAttribute("aria-expanded", "true");
    const row = entry.closest("[data-log-offset]") as HTMLElement | null;
    expect(row).not.toBeNull();
    if (!row) return;
    const rowScope = within(row);
    const hide = rowScope.getByRole("button", { name: /Hide entry/ });
    expect(hide).toBeVisible();
    await waitFor(() =>
      expect(row.querySelector(".kumo-shiki")).not.toBeNull(),
    );
    expect(row.querySelector("pre")?.textContent).toContain(
      '"message": "Cadmus started with ID test"',
    );
    expect(rowScope.getByRole("button", { name: "Copy" })).toBeVisible();

    await userEvent.click(hide);
    expect(entry).toHaveAttribute("aria-expanded", "false");
    expect(rowScope.getByRole("button", { name: /Show entry/ })).toBeVisible();
  },
};

export const ViewerSelecting: Story = {
  args: { initialLog: currentRun },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const select = await canvas.findByRole(
      "button",
      { name: "Select lines" },
      { timeout: 5000 },
    );
    await waitFor(() => expect(select).toBeEnabled(), { timeout: 5000 });
    await userEvent.click(select);
    const done = await canvas.findByRole("button", { name: "Done" });
    expect(done).toHaveAttribute("aria-pressed", "true");

    const label = sampleLines[0].slice(0, 120);
    const checkbox = await canvas.findByRole("checkbox", { name: label });
    expect(checkbox).not.toBeChecked();
    expect(canvas.getByRole("button", { name: "Copy 0 lines" })).toBeDisabled();

    await userEvent.click(canvas.getByText("Cadmus started with ID test"));
    await waitFor(() => expect(checkbox).toBeChecked());
    const copyOne = await canvas.findByRole("button", { name: "Copy 1 line" });
    expect(copyOne).toBeEnabled();

    const clipboard = stubClipboard();
    try {
      await userEvent.click(copyOne);
      await waitFor(() =>
        expect(clipboard.writeText).toHaveBeenCalledWith(sampleLines[0]),
      );
      expect(await canvas.findByRole("status")).toHaveTextContent(
        "Copied 1 line",
      );
    } finally {
      clipboard.restore();
    }

    await userEvent.click(done);
    const selectAgain = canvas.getByRole("button", { name: "Select lines" });
    expect(selectAgain).toHaveAttribute("aria-pressed", "false");
    expect(canvas.queryAllByRole("checkbox")).toHaveLength(0);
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
    const list = canvasElement.querySelector("ul[aria-busy]");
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

export const Paging: Story = {
  args: { initialLog: pagingLog, api: pagingApi },
  decorators: [
    (Story) => (
      <div
        style={{ height: "100vh", display: "flex", flexDirection: "column" }}
      >
        <Story />
      </div>
    ),
  ],
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    expect(await canvas.findByText(/240 lines · 28 KB/)).toHaveTextContent(
      `240 lines · 28 KB · ${PAGING_TIMESTAMP} to ${PAGING_TIMESTAMP}`,
    );
    await waitFor(
      () => {
        expect(canvas.queryByRole("button", { name: "Stop" })).toBeNull();
        expect(
          canvasElement.querySelector('[data-log-offset="28680"]'),
        ).not.toBeNull();
      },
      { timeout: 5000 },
    );
    expect(pagingRead).toHaveBeenCalledTimes(1);
    expect(pagingRead.mock.calls[0]?.[1]).toMatchObject({
      logId: pagingLog.id,
      fromEnd: true,
      direction: "backward",
    });

    const older = canvas.getByRole("button", { name: "Load older lines" });
    const newer = canvas.getByRole("button", { name: "Load newer lines" });
    expect(older).toBeEnabled();
    expect(newer).toBeDisabled();

    await userEvent.click(older);
    await waitFor(() => expect(pagingRead).toHaveBeenCalledTimes(2));
    expect(pagingRead.mock.calls[1]?.[1]).toMatchObject({
      logId: pagingLog.id,
      fromEnd: false,
      cursor: 24000,
      direction: "backward",
    });
    await waitFor(() =>
      expect(canvas.queryByRole("button", { name: "Stop" })).toBeNull(),
    );
    expect(
      canvas.getByRole("button", { name: "Load older lines" }),
    ).toBeEnabled();
    expect(
      canvas.getByRole("button", { name: "Load newer lines" }),
    ).toBeDisabled();

    await userEvent.click(canvas.getByRole("button", { name: "Start" }));
    expect(
      await canvas.findByRole("button", { name: "Stop" }, { timeout: 3000 }),
    ).toBeVisible();
    await waitFor(
      () => expect(canvas.queryByRole("button", { name: "Stop" })).toBeNull(),
      { timeout: 5000 },
    );
    await waitFor(
      () => {
        const row = canvasElement.querySelector('[data-log-offset="0"]');
        expect(row).not.toBeNull();
        expect(
          within(row as HTMLElement).getByText("x".repeat(40)),
        ).toBeVisible();
      },
      { timeout: 5000 },
    );
    expect(pagingRead.mock.calls[2]?.[1]).toMatchObject({
      logId: pagingLog.id,
      fromEnd: false,
      cursor: 0,
      direction: "forward",
    });

    await userEvent.click(canvas.getByRole("button", { name: "End" }));
    expect(
      await canvas.findByRole("button", { name: "Stop" }, { timeout: 3000 }),
    ).toBeVisible();
    await waitFor(
      () => expect(canvas.queryByRole("button", { name: "Stop" })).toBeNull(),
      { timeout: 5000 },
    );
    await waitFor(
      () => {
        expect(
          canvasElement.querySelector('[data-log-offset="28680"]'),
        ).not.toBeNull();
      },
      { timeout: 5000 },
    );
    expect(pagingRead.mock.calls[3]?.[1]).toMatchObject({
      logId: pagingLog.id,
      fromEnd: true,
      direction: "backward",
    });
    expect(canvas.getByText(/240 lines · 28 KB/)).toBeVisible();
  },
};
