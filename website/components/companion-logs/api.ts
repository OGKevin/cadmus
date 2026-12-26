import type {
  LogDownloadEvent,
  LogFile,
  LogPage,
  LogReadRequest,
  LogSummary,
} from "@/lib/companion";

export type CompanionLogsApi = {
  listLogs: (token: string) => Promise<LogFile[]>;
  readLogPage: (
    token: string,
    request: LogReadRequest,
    signal?: AbortSignal,
  ) => Promise<LogPage>;
  summarizeLog: (
    token: string,
    logId: string,
    onSummary: (summary: LogSummary) => void,
    signal?: AbortSignal,
  ) => Promise<void>;
  downloadLogs: (
    token: string,
    logIds: string[],
    onEvent: (event: LogDownloadEvent) => void,
    signal?: AbortSignal,
  ) => Promise<void>;
};
