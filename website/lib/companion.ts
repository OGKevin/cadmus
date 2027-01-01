export const EXTENSIONS = [
  "EXTENSION_CBR",
  "EXTENSION_CBZ",
  "EXTENSION_DJVU",
  "EXTENSION_EPUB",
  "EXTENSION_FB2",
  "EXTENSION_HTML",
  "EXTENSION_JPEG",
  "EXTENSION_JPG",
  "EXTENSION_MOBI",
  "EXTENSION_OXPS",
  "EXTENSION_PDF",
  "EXTENSION_PNG",
  "EXTENSION_SVG",
  "EXTENSION_TXT",
  "EXTENSION_WEBP",
  "EXTENSION_XPS",
] as const;
export type Extension = (typeof EXTENSIONS)[number];

export const BUTTON_SCHEMES = [
  "BUTTON_SCHEME_NATURAL",
  "BUTTON_SCHEME_INVERTED",
] as const;
export type ButtonScheme = (typeof BUTTON_SCHEMES)[number];

export const STARTUP_MODES = [
  "STARTUP_MODE_HOME",
  "STARTUP_MODE_LAST_FILE",
] as const;
export type StartupMode = (typeof STARTUP_MODES)[number];

export const AUTOSLEEP_MODES = [
  "AUTOSLEEP_MODE_OFF",
  "AUTOSLEEP_MODE_FREEZE",
  "AUTOSLEEP_MODE_MEM",
] as const;
export type AutosleepMode = (typeof AUTOSLEEP_MODES)[number];

export const FINISHED_ACTIONS = [
  "FINISHED_ACTION_NOTIFY",
  "FINISHED_ACTION_CLOSE",
  "FINISHED_ACTION_GO_TO_NEXT",
] as const;
export type FinishedAction = (typeof FINISHED_ACTIONS)[number];

export const LIBRARY_FINISHED_ACTIONS = [
  "LIBRARY_FINISHED_ACTION_INHERIT",
  "LIBRARY_FINISHED_ACTION_NOTIFY",
  "LIBRARY_FINISHED_ACTION_CLOSE",
  "LIBRARY_FINISHED_ACTION_GO_TO_NEXT",
] as const;
export type LibraryFinishedAction = (typeof LIBRARY_FINISHED_ACTIONS)[number];

export const LOG_LEVELS = [
  "LOG_LEVEL_TRACE",
  "LOG_LEVEL_DEBUG",
  "LOG_LEVEL_INFO",
  "LOG_LEVEL_WARN",
  "LOG_LEVEL_ERROR",
] as const;
export type LogLevel = (typeof LOG_LEVELS)[number];

export const INTERMISSION_KINDS = [
  "INTERMISSION_KIND_SUSPEND",
  "INTERMISSION_KIND_POWER_OFF",
  "INTERMISSION_KIND_SHARE",
] as const;
export type IntermissionKind = (typeof INTERMISSION_KINDS)[number];

export const BUILTIN_IMAGES = [
  "BUILTIN_IMAGE_LOGO",
  "BUILTIN_IMAGE_COVER",
  "BUILTIN_IMAGE_CALENDAR",
  "BUILTIN_IMAGE_BLANK",
  "BUILTIN_IMAGE_BLANK_INVERTED",
] as const;
export type BuiltinImage = (typeof BUILTIN_IMAGES)[number];

export type Coordinates = {
  latitude: number;
  longitude: number;
};

export type GeneralSettings = {
  locale: string;
  autoShare: boolean;
  autoTime: boolean;
  ntpServer: string;
  autoFrontlight: boolean;
  autoFrontlightNightBrightness: number;
  autoFrontlightManualCoordinates?: Coordinates;
  wifiIdleTimeout: number;
  buttonScheme: ButtonScheme;
  keyboardLayout: string;
  settingsRetention: number;
  dbBackupRetention: number;
  startupMode: StartupMode;
};

export type PowerSettings = {
  autoSuspend: number;
  autoPowerOff: number;
  sleepCover: boolean;
  autosleepMode?: AutosleepMode;
  indicateAutosleepLed?: boolean;
  autosleepGrace?: number;
};

export type RefreshRateOverride = {
  extension: Extension;
  regular: number;
  inverted: number;
};

export type ReaderSettings = {
  fontFamily: string;
  finished: FinishedAction;
  ditheredKinds: Extension[];
  refreshRateRegular: number;
  refreshRateInverted: number;
  refreshRateOverrides: RefreshRateOverride[];
};

export type IntermissionImage =
  { kind: "builtin"; builtin: BuiltinImage } | { kind: "path"; path: string };

export type IntermissionSettings = {
  suspend: IntermissionImage;
  powerOff: IntermissionImage;
  share: IntermissionImage;
  fillColor: string;
};

export type TelemetrySettings = {
  loggingEnabled: boolean;
  logLevel: LogLevel;
  enableThirdPartyLog: boolean;
  otlpEndpoint?: string;
  pyroscopeEndpoint?: string;
  enableKernLog?: boolean;
  enableDbusLog?: boolean;
};

export type ImportSettings = {
  syncMetadata: boolean;
  metadataKinds: Extension[];
  allowedKinds: Extension[];
};

export type Library = {
  name: string;
  path: string;
  finished: LibraryFinishedAction;
};

export type AvailableOptions = {
  fontFamilies: string[];
  keyboardLayouts: string[];
  locales: string[];
  autosleepModes: AutosleepMode[];
};

export type SettingsDocument = {
  general: GeneralSettings;
  power: PowerSettings;
  reader: ReaderSettings;
  intermissions: IntermissionSettings;
  telemetry: TelemetrySettings;
  import: ImportSettings;
  libraries: Library[];
  selectedLibrary: number;
  available: AvailableOptions;
};

/** Every field is optional; absent fields are left unchanged on the device. */
export type SettingsPatch = {
  general?: Partial<GeneralSettings> & {
    clearAutoFrontlightManualCoordinates?: boolean;
  };
  power?: Partial<PowerSettings>;
  reader?: Partial<
    Pick<
      ReaderSettings,
      | "fontFamily"
      | "finished"
      | "ditheredKinds"
      | "refreshRateRegular"
      | "refreshRateInverted"
    >
  >;
  intermissions?: Partial<Pick<IntermissionSettings, "fillColor">>;
  telemetry?: Partial<TelemetrySettings>;
  import?: Partial<ImportSettings>;
};

export type LibraryUpdate = {
  name?: string;
  path?: string;
  finished?: LibraryFinishedAction;
};

export type DirectoryEntry = {
  name: string;
  path: string;
  directory: boolean;
};

export type DirectoryListing = {
  path: string;
  parent: string | null;
  entries: DirectoryEntry[];
};

const settingsUrl = (method: string) =>
  `/cadmus.api.shared.v1.Settings/${method}`;
const watchUrl = "/cadmus.api.public.v1.Status/Watch";
const statusUrl = "/cadmus.api.public.v1.Status/GetStatus";
const checkPinUrl = "/cadmus.api.public.v1.Status/CheckPin";
const listDirectoryUrl = "/cadmus.api.shared.v1.FileOps/ListDirectory";
const getFileUrl = "/cadmus.api.shared.v1.FileOps/GetFile";
const logsListUrl = "/cadmus.api.public.v1.Logs/List";
const logsReadUrl = "/cadmus.api.public.v1.Logs/Read";
const logsSummarizeUrl = "/cadmus.api.public.v1.Logs/Summarize";
const logsDownloadUrl = "/cadmus.api.public.v1.Logs/Download";
const otaOverviewUrl = "/cadmus.api.public.v1.Ota/GetOverview";
const otaListPullRequestsUrl = "/cadmus.api.public.v1.Ota/ListPullRequests";
const otaGetBuildStatusUrl = "/cadmus.api.public.v1.Ota/GetBuildStatus";
const otaGetPullRequestUrl = "/cadmus.api.public.v1.Ota/GetPullRequest";
const otaStartSignInUrl = "/cadmus.api.public.v1.Ota/StartSignIn";
const otaGetSignInUrl = "/cadmus.api.public.v1.Ota/GetSignIn";
const otaInstallUrl = "/cadmus.api.public.v1.Ota/Install";
const dictionariesUrl = (method: string) =>
  `/cadmus.api.public.v1.Dictionaries/${method}`;

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function invalidField(
  path: string,
  key: string,
  value: unknown,
  expected: string,
): Error {
  return new Error(
    `Companion settings ${path} field ${key} is ${JSON.stringify(value)}; expected ${expected}`,
  );
}

function wireMessage(
  parent: Record<string, unknown>,
  key: string,
  path: string,
): Record<string, unknown> {
  const value = parent[key];
  if (value === undefined) return {};
  if (!isRecord(value)) throw invalidField(path, key, value, "an object");
  return value;
}

function wireBool(
  record: Record<string, unknown>,
  key: string,
  path: string,
): boolean {
  const value = record[key];
  if (value === undefined) return false;
  if (typeof value !== "boolean") {
    throw invalidField(path, key, value, "a boolean");
  }
  return value;
}

function wireNumber(
  record: Record<string, unknown>,
  key: string,
  path: string,
): number {
  const value = record[key];
  if (value === undefined) return 0;
  if (typeof value !== "number" || !Number.isFinite(value)) {
    throw invalidField(path, key, value, "a number");
  }
  return value;
}

function wireString(
  record: Record<string, unknown>,
  key: string,
  path: string,
): string {
  const value = record[key];
  if (value === undefined) return "";
  if (typeof value !== "string") {
    throw invalidField(path, key, value, "a string");
  }
  return value;
}

function wireOptionalBool(
  record: Record<string, unknown>,
  key: string,
  path: string,
): boolean | undefined {
  return record[key] === undefined ? undefined : wireBool(record, key, path);
}

function wireEnumValue<T extends string>(
  value: unknown,
  values: readonly T[],
  path: string,
  key: string,
): T {
  const match = values.find((candidate) => candidate === value);
  if (match === undefined) {
    throw invalidField(path, key, value, `one of ${values.join(", ")}`);
  }
  return match;
}

function wireEnum<T extends string>(
  record: Record<string, unknown>,
  key: string,
  path: string,
  values: readonly T[],
): T {
  return wireEnumValue(record[key], values, path, key);
}

function wireList<T>(
  record: Record<string, unknown>,
  key: string,
  path: string,
  item: (value: unknown) => T,
): T[] {
  const value = record[key];
  if (value === undefined) return [];
  if (!Array.isArray(value)) throw invalidField(path, key, value, "a list");
  return value.map((entry: unknown) => item(entry));
}

function wireExtensions(
  record: Record<string, unknown>,
  key: string,
  path: string,
): Extension[] {
  return wireList(record, key, path, (value) =>
    wireEnumValue(value, EXTENSIONS, path, key),
  );
}

function wireStrings(
  record: Record<string, unknown>,
  key: string,
  path: string,
): string[] {
  return wireList(record, key, path, (value) => {
    if (typeof value !== "string") {
      throw invalidField(path, key, value, "a list of strings");
    }
    return value;
  });
}

function parseGeneral(parent: Record<string, unknown>): GeneralSettings {
  const path = "general";
  const record = wireMessage(parent, path, "root");
  const coordinates = record.autoFrontlightManualCoordinates;
  let manualCoordinates: Coordinates | undefined;
  if (coordinates !== undefined) {
    if (!isRecord(coordinates)) {
      throw invalidField(
        path,
        "autoFrontlightManualCoordinates",
        coordinates,
        "an object",
      );
    }
    manualCoordinates = {
      latitude: wireNumber(coordinates, "latitude", path),
      longitude: wireNumber(coordinates, "longitude", path),
    };
  }
  return {
    locale: wireString(record, "locale", path),
    autoShare: wireBool(record, "autoShare", path),
    autoTime: wireBool(record, "autoTime", path),
    ntpServer: wireString(record, "ntpServer", path),
    autoFrontlight: wireBool(record, "autoFrontlight", path),
    autoFrontlightNightBrightness: wireNumber(
      record,
      "autoFrontlightNightBrightness",
      path,
    ),
    autoFrontlightManualCoordinates: manualCoordinates,
    wifiIdleTimeout: wireNumber(record, "wifiIdleTimeout", path),
    buttonScheme: wireEnum(record, "buttonScheme", path, BUTTON_SCHEMES),
    keyboardLayout: wireString(record, "keyboardLayout", path),
    settingsRetention: wireNumber(record, "settingsRetention", path),
    dbBackupRetention: wireNumber(record, "dbBackupRetention", path),
    startupMode: wireEnum(record, "startupMode", path, STARTUP_MODES),
  };
}

function parsePower(parent: Record<string, unknown>): PowerSettings {
  const path = "power";
  const record = wireMessage(parent, path, "root");
  return {
    autoSuspend: wireNumber(record, "autoSuspend", path),
    autoPowerOff: wireNumber(record, "autoPowerOff", path),
    sleepCover: wireBool(record, "sleepCover", path),
    autosleepMode:
      record.autosleepMode === undefined
        ? undefined
        : wireEnum(record, "autosleepMode", path, AUTOSLEEP_MODES),
    indicateAutosleepLed: wireOptionalBool(
      record,
      "indicateAutosleepLed",
      path,
    ),
    autosleepGrace:
      record.autosleepGrace === undefined
        ? undefined
        : wireNumber(record, "autosleepGrace", path),
  };
}

function parseRefreshRateOverride(value: unknown): RefreshRateOverride {
  const path = "reader.refreshRateOverrides";
  if (!isRecord(value)) {
    throw invalidField(path, "entry", value, "an object");
  }
  return {
    extension: wireEnum(value, "extension", path, EXTENSIONS),
    regular: wireNumber(value, "regular", path),
    inverted: wireNumber(value, "inverted", path),
  };
}

function parseReader(parent: Record<string, unknown>): ReaderSettings {
  const path = "reader";
  const record = wireMessage(parent, path, "root");
  return {
    fontFamily: wireString(record, "fontFamily", path),
    finished: wireEnum(record, "finished", path, FINISHED_ACTIONS),
    ditheredKinds: wireExtensions(record, "ditheredKinds", path),
    refreshRateRegular: wireNumber(record, "refreshRateRegular", path),
    refreshRateInverted: wireNumber(record, "refreshRateInverted", path),
    refreshRateOverrides: wireList(
      record,
      "refreshRateOverrides",
      path,
      parseRefreshRateOverride,
    ),
  };
}

function parseIntermissionImage(
  parent: Record<string, unknown>,
  key: string,
  path: string,
): IntermissionImage {
  const record = parent[key];
  const where = `${path}.${key}`;
  if (!isRecord(record)) {
    throw invalidField(path, key, record, "an object with builtin or path");
  }
  if (record.path !== undefined) {
    return { kind: "path", path: wireString(record, "path", where) };
  }
  return {
    kind: "builtin",
    builtin: wireEnum(record, "builtin", where, BUILTIN_IMAGES),
  };
}

function parseIntermissions(
  parent: Record<string, unknown>,
): IntermissionSettings {
  const path = "intermissions";
  const record = wireMessage(parent, path, "root");
  return {
    suspend: parseIntermissionImage(record, "suspend", path),
    powerOff: parseIntermissionImage(record, "powerOff", path),
    share: parseIntermissionImage(record, "share", path),
    fillColor: wireString(record, "fillColor", path),
  };
}

function parseTelemetry(parent: Record<string, unknown>): TelemetrySettings {
  const path = "telemetry";
  const record = wireMessage(parent, path, "root");
  return {
    loggingEnabled: wireBool(record, "loggingEnabled", path),
    logLevel: wireEnum(record, "logLevel", path, LOG_LEVELS),
    enableThirdPartyLog: wireBool(record, "enableThirdPartyLog", path),
    otlpEndpoint:
      record.otlpEndpoint === undefined
        ? undefined
        : wireString(record, "otlpEndpoint", path),
    pyroscopeEndpoint:
      record.pyroscopeEndpoint === undefined
        ? undefined
        : wireString(record, "pyroscopeEndpoint", path),
    enableKernLog: wireOptionalBool(record, "enableKernLog", path),
    enableDbusLog: wireOptionalBool(record, "enableDbusLog", path),
  };
}

function parseImport(parent: Record<string, unknown>): ImportSettings {
  const path = "import";
  const record = wireMessage(parent, path, "root");
  return {
    syncMetadata: wireBool(record, "syncMetadata", path),
    metadataKinds: wireExtensions(record, "metadataKinds", path),
    allowedKinds: wireExtensions(record, "allowedKinds", path),
  };
}

function parseLibrary(value: unknown): Library {
  const path = "libraries";
  if (!isRecord(value)) throw invalidField(path, "entry", value, "an object");
  return {
    name: wireString(value, "name", path),
    path: wireString(value, "path", path),
    finished: wireEnum(value, "finished", path, LIBRARY_FINISHED_ACTIONS),
  };
}

function parseAvailable(parent: Record<string, unknown>): AvailableOptions {
  const path = "available";
  const record = wireMessage(parent, path, "root");
  return {
    fontFamilies: wireStrings(record, "fontFamilies", path),
    keyboardLayouts: wireStrings(record, "keyboardLayouts", path),
    locales: wireStrings(record, "locales", path),
    autosleepModes: wireList(record, "autosleepModes", path, (value) =>
      wireEnumValue(value, AUTOSLEEP_MODES, path, "autosleepModes"),
    ),
  };
}

export function parseSettingsDocument(value: unknown): SettingsDocument {
  if (!isRecord(value)) {
    throw new Error("Companion settings response is invalid");
  }
  return {
    general: parseGeneral(value),
    power: parsePower(value),
    reader: parseReader(value),
    intermissions: parseIntermissions(value),
    telemetry: parseTelemetry(value),
    import: parseImport(value),
    libraries: wireList(value, "libraries", "root", parseLibrary),
    selectedLibrary: wireNumber(value, "selectedLibrary", "root"),
    available: parseAvailable(value),
  };
}

function parseDirectoryListing(value: unknown): DirectoryListing {
  if (!isRecord(value)) {
    throw new Error("Companion directory response is invalid");
  }
  const path = typeof value.path === "string" ? value.path : "";
  const parent =
    typeof value.parent === "string" && value.parent !== ""
      ? value.parent
      : null;
  const entries = Array.isArray(value.entries)
    ? value.entries.flatMap((item) => {
        if (!isRecord(item)) return [];
        if (typeof item.name !== "string" || typeof item.path !== "string") {
          return [];
        }
        return [
          {
            name: item.name,
            path: item.path,
            directory: item.directory === true,
          },
        ];
      })
    : [];
  return { path, parent, entries };
}

function decodeBase64(value: string): ArrayBuffer {
  try {
    const binary = atob(value);
    const bytes = new Uint8Array(binary.length);
    for (let i = 0; i < binary.length; i += 1) {
      bytes[i] = binary.charCodeAt(i);
    }
    return bytes.buffer;
  } catch {
    throw new Error("Companion response is invalid");
  }
}

const CONNECT_STREAM_TYPE = "application/connect+json";

function connectFrame(payload: string): Uint8Array<ArrayBuffer> {
  const bytes = new TextEncoder().encode(payload);
  const frame = new Uint8Array(5 + bytes.length);
  new DataView(frame.buffer).setUint32(1, bytes.length);
  frame.set(bytes, 5);
  return frame;
}

function mergeBytes(head: Uint8Array, tail: Uint8Array): Uint8Array {
  const merged = new Uint8Array(head.length + tail.length);
  merged.set(head);
  merged.set(tail, head.length);
  return merged;
}

function parseFrameJson(payload: Uint8Array): unknown {
  try {
    return JSON.parse(new TextDecoder().decode(payload)) as unknown;
  } catch {
    throw new Error(
      "Companion stream response frame is not JSON; expected application/connect+json frames",
    );
  }
}

function connectStreamError(error: Record<string, unknown>): Error {
  const code = typeof error.code === "string" ? error.code : "unknown";
  const message = typeof error.message === "string" ? error.message : code;
  return Object.assign(
    new Error(`Companion request failed: ${code}: ${message}`),
    { status: code === "unauthenticated" ? 401 : 500, code },
  );
}

async function readConnectMessages(
  response: Response,
  onMessage: (message: unknown) => void,
): Promise<void> {
  const body = response.body;
  if (!body) {
    throw new Error("Companion stream response is empty");
  }
  const reader = body.getReader();
  try {
    let buffer: Uint8Array<ArrayBufferLike> = new Uint8Array(0);
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      buffer = buffer.length === 0 ? value : mergeBytes(buffer, value);
      let offset = 0;
      while (buffer.length - offset >= 5) {
        const flags = buffer[offset];
        const length =
          buffer[offset + 1] * 2 ** 24 +
          buffer[offset + 2] * 2 ** 16 +
          buffer[offset + 3] * 2 ** 8 +
          buffer[offset + 4];
        if (buffer.length - offset < 5 + length) break;
        const payload = buffer.subarray(offset + 5, offset + 5 + length);
        offset += 5 + length;
        if (flags === 0x02) {
          const message = parseFrameJson(payload);
          const error = isRecord(message) ? message.error : undefined;
          if (isRecord(error)) throw connectStreamError(error);
          return;
        }
        if (flags !== 0x00) {
          throw new Error(
            `Companion stream response frame flag ${flags} is not a JSON message frame; expected 0 or 2`,
          );
        }
        onMessage(parseFrameJson(payload));
      }
      buffer =
        offset === 0
          ? buffer
          : offset === buffer.length
            ? new Uint8Array(0)
            : buffer.slice(offset);
    }
    throw new Error(
      "Companion stream response ended without an end-of-stream frame; expected application/connect+json frames",
    );
  } catch (error) {
    await reader.cancel().catch(() => {});
    throw error;
  }
}

async function parseFileChunks(response: Response): Promise<Blob> {
  const parts: ArrayBuffer[] = [];
  let contentType = "";
  await readConnectMessages(response, (message) => {
    if (
      !isRecord(message) ||
      (message.data !== undefined && typeof message.data !== "string")
    ) {
      throw new Error(
        `Companion file response frame is ${JSON.stringify(message)}; expected a FileChunk message {"data"?, "contentType"?}`,
      );
    }
    if (!contentType && typeof message.contentType === "string") {
      contentType = message.contentType;
    }
    parts.push(
      decodeBase64(typeof message.data === "string" ? message.data : ""),
    );
  });
  return new Blob(parts, { type: contentType || "application/octet-stream" });
}

async function requestError(response: Response): Promise<Error> {
  const body: unknown = await response.json().catch(() => null);
  const message =
    isRecord(body) && typeof body.message === "string" && body.message
      ? body.message
      : "Companion request failed";
  const code =
    isRecord(body) && typeof body.code === "string" ? body.code : undefined;
  return Object.assign(new Error(message), { status: response.status, code });
}

/**
 * The PIN gate decides, in one place, whether a request may present a PIN.
 * While a connection hook is attached, only a probe (`CheckPin`) may present a
 * PIN that is not confirmed for the current device session; every other
 * request waits for the confirmation and fails locally, without calling
 * `fetch`, once its PIN was rejected. With no hook attached the gate is open.
 */
let gateUsers = 0;
let gateSession = 0;
let confirmedPin: string | null = null;
let rejectedPins = new Set<string>();
type GateWaiter = { resolve: () => void; reject: (error: Error) => void };
let gateWaiters: GateWaiter[] = [];
const rejectionListeners = new Set<(pin: string) => void>();

type PinCheck = {
  pin: string;
  session: number;
  outcome: Promise<void>;
  settled: boolean;
};
let lastPinCheck: PinCheck | null = null;

function abortedError(): Error {
  return Object.assign(new Error("Companion request was aborted"), {
    name: "AbortError",
  });
}

function rejectGateWaiters(error: Error) {
  const waiters = gateWaiters;
  gateWaiters = [];
  for (const waiter of waiters) waiter.reject(error);
}

function wakeGateWaiters() {
  const waiters = gateWaiters;
  gateWaiters = [];
  for (const waiter of waiters) waiter.resolve();
}

function resetPinGate() {
  gateSession += 1;
  confirmedPin = null;
  rejectedPins = new Set();
  rejectGateWaiters(
    Object.assign(new Error("Companion connection closed"), {
      name: "AbortError",
    }),
  );
}

/** Closes the gate for a new connection hook; the returned function detaches it. */
export function attachPinGate(): () => void {
  if (gateUsers === 0) resetPinGate();
  gateUsers += 1;
  let attached = true;
  return () => {
    if (!attached) return;
    attached = false;
    gateUsers -= 1;
    if (gateUsers === 0) resetPinGate();
  };
}

/** A new device session began: no PIN is confirmed until `CheckPin` succeeds again. */
export function startPinSession(): void {
  gateSession += 1;
  confirmedPin = null;
}

export function currentPinSession(): number {
  return gateSession;
}

/** Opens the gate for `pin` if it was checked in `session`, which must still be current. */
export function confirmPin(pin: string, session: number): void {
  if (gateUsers === 0 || session !== gateSession || rejectedPins.has(pin)) {
    return;
  }
  confirmedPin = pin;
  wakeGateWaiters();
}

/** Remembers that the device refused `pin`, fails its waiting requests, and tells listeners once. */
export function markPinRejected(pin: string): void {
  if (gateUsers === 0 || rejectedPins.has(pin)) return;
  rejectedPins.add(pin);
  if (confirmedPin === pin) confirmedPin = null;
  if (lastPinCheck?.pin === pin && lastPinCheck.settled) lastPinCheck = null;
  wakeGateWaiters();
  for (const listener of rejectionListeners) listener(pin);
}

/** Lets a PIN the user typed again be presented even though it was rejected before. */
export function allowPin(pin: string): void {
  rejectedPins.delete(pin);
  if (lastPinCheck?.pin === pin) lastPinCheck = null;
}

/** Forgets a CheckPin outcome so the next check contacts the device again. */
export function clearPinCheck(pin: string): void {
  if (lastPinCheck?.pin === pin) lastPinCheck = null;
}

/** Fails every request waiting for PIN confirmation when no check can complete. */
export function failPinGate(): void {
  rejectGateWaiters(
    Object.assign(new Error("Companion PIN could not be checked"), {
      code: "unavailable",
    }),
  );
}

export function isPinRejected(pin: string): boolean {
  return rejectedPins.has(pin);
}

export function onPinRejected(listener: (pin: string) => void): () => void {
  rejectionListeners.add(listener);
  return () => {
    rejectionListeners.delete(listener);
  };
}

function localUnauthorized(): Error {
  return Object.assign(new Error("Companion PIN was rejected"), {
    status: 401,
    code: "unauthenticated",
  });
}

async function admitPin(
  pin: string,
  probe: boolean,
  signal?: AbortSignal,
): Promise<void> {
  for (;;) {
    if (gateUsers === 0) return;
    if (signal?.aborted) throw abortedError();
    if (rejectedPins.has(pin)) throw localUnauthorized();
    if (probe || confirmedPin === pin) return;
    const { promise, resolve, reject } = Promise.withResolvers<void>();
    const waiter: GateWaiter = {
      resolve: () => resolve(),
      reject,
    };
    gateWaiters.push(waiter);
    const onAbort = () => {
      const index = gateWaiters.indexOf(waiter);
      if (index !== -1) gateWaiters.splice(index, 1);
      reject(abortedError());
    };
    signal?.addEventListener("abort", onAbort, { once: true });
    try {
      await promise;
    } finally {
      signal?.removeEventListener("abort", onAbort);
    }
  }
}

async function withPin<T>(
  pin: string,
  probe: boolean,
  send: () => Promise<T>,
  signal?: AbortSignal,
): Promise<T> {
  await admitPin(pin, probe, signal);
  if (signal?.aborted) throw abortedError();
  try {
    return await send();
  } catch (error) {
    if (isUnauthorized(error)) markPinRejected(pin);
    throw error;
  }
}

/** Calls a unary RPC with the PIN and returns its JSON answer. */
export async function postJson(
  token: string,
  url: string,
  body: unknown,
  probe = false,
  signal?: AbortSignal,
): Promise<unknown> {
  return withPin(
    token,
    probe,
    async () => {
      const response = await fetch(url, {
        method: "POST",
        cache: "no-store",
        referrerPolicy: "no-referrer",
        headers: {
          Authorization: `Bearer ${token}`,
          "Content-Type": "application/json",
          "Connect-Protocol-Version": "1",
        },
        body: JSON.stringify(body),
        signal,
      });
      if (!response.ok) throw await requestError(response);
      const text = await response.text();
      if (!text) return {};
      return JSON.parse(text) as unknown;
    },
    signal,
  );
}

export async function getFile(token: string, path: string): Promise<Blob> {
  return withPin(token, false, async () => {
    const response = await fetch(getFileUrl, {
      method: "POST",
      cache: "no-store",
      referrerPolicy: "no-referrer",
      headers: {
        Authorization: `Bearer ${token}`,
        "Content-Type": CONNECT_STREAM_TYPE,
        "Connect-Protocol-Version": "1",
      },
      body: connectFrame(JSON.stringify({ path })),
    });
    if (!response.ok) throw await requestError(response);
    const type = response.headers.get("content-type") ?? "";
    if (!type.startsWith(CONNECT_STREAM_TYPE)) {
      throw new Error(
        `Companion file response content type is ${type}; expected ${CONNECT_STREAM_TYPE} frames`,
      );
    }
    return parseFileChunks(response);
  });
}

export function isUnauthorized(error: unknown): boolean {
  if (typeof error !== "object" || error === null || !("status" in error)) {
    return false;
  }
  return error.status === 401;
}

export type CompanionFailure =
  { kind: "unauthorized" } | { kind: "visible"; message: string };

export function classifyCompanionFailure(error: unknown): CompanionFailure {
  if (isUnauthorized(error)) return { kind: "unauthorized" };
  return {
    kind: "visible",
    message: error instanceof Error ? error.message : String(error),
  };
}

async function callSettings(
  token: string,
  method: string,
  body: unknown,
): Promise<SettingsDocument> {
  return parseSettingsDocument(
    await postJson(token, settingsUrl(method), body),
  );
}

export function getSettings(token: string): Promise<SettingsDocument> {
  return callSettings(token, "GetSettings", {});
}

export function updateSettings(
  token: string,
  patch: SettingsPatch,
): Promise<SettingsDocument> {
  const { ditheredKinds, ...reader } = patch.reader ?? {};
  const { metadataKinds, allowedKinds, ...importPatch } = patch.import ?? {};
  return callSettings(token, "UpdateSettings", {
    ...patch,
    reader: patch.reader && {
      ...reader,
      ditheredKinds: ditheredKinds && { extensions: ditheredKinds },
    },
    import: patch.import && {
      ...importPatch,
      metadataKinds: metadataKinds && { extensions: metadataKinds },
      allowedKinds: allowedKinds && { extensions: allowedKinds },
    },
  });
}

export function addLibrary(
  token: string,
  library: { name: string; path: string; finished?: LibraryFinishedAction },
): Promise<SettingsDocument> {
  return callSettings(token, "AddLibrary", library);
}

/** A library is addressed by its position and the path read for it. */
export function updateLibrary(
  token: string,
  target: { index: number; pathKey: string },
  update: LibraryUpdate,
): Promise<SettingsDocument> {
  return callSettings(token, "UpdateLibrary", { ...target, ...update });
}

export function removeLibrary(
  token: string,
  target: { index: number; pathKey: string },
): Promise<SettingsDocument> {
  return callSettings(token, "RemoveLibrary", target);
}

export function setIntermissionImage(
  token: string,
  kind: IntermissionKind,
  image: IntermissionImage,
): Promise<SettingsDocument> {
  const choice =
    image.kind === "builtin"
      ? { builtin: image.builtin }
      : { path: image.path };
  return callSettings(token, "SetIntermissionImage", { kind, ...choice });
}

export function setRefreshRateOverride(
  token: string,
  override: RefreshRateOverride,
): Promise<SettingsDocument> {
  return callSettings(token, "SetRefreshRateOverride", override);
}

export function removeRefreshRateOverride(
  token: string,
  extension: Extension,
): Promise<SettingsDocument> {
  return callSettings(token, "RemoveRefreshRateOverride", { extension });
}

export async function listDirectory(
  token: string,
  path: string,
  extensions?: string[],
): Promise<DirectoryListing> {
  const body =
    extensions && extensions.length > 0 ? { path, extensions } : { path };
  return parseDirectoryListing(await postJson(token, listDirectoryUrl, body));
}

export type CompanionStatus = {
  version: string;
  hostname: string;
  locale: string;
};

export type GoodbyeReason =
  | "stopped"
  | "sleep"
  | "pinLockout"
  | "usbShare"
  | "otaHandOff"
  | "unspecified";

export type CompanionEvent =
  | { kind: "status"; status: CompanionStatus }
  | { kind: "keepAlive" }
  | { kind: "goodbye"; reason: GoodbyeReason };

function statusText(body: Record<string, unknown>, key: string) {
  const value = body[key];
  return typeof value === "string" ? value : "";
}

function statusNumber(record: Record<string, unknown>, key: string) {
  const value = record[key];
  if (typeof value === "number") return value;
  if (typeof value === "string" && value.trim() !== "") {
    const parsed = Number(value);
    return Number.isFinite(parsed) ? parsed : 0;
  }
  return 0;
}

function versionText(body: Record<string, unknown>) {
  const version = body.version;
  if (!isRecord(version)) return "";
  const numbers = ["major", "minor", "patch"].map((key) =>
    statusNumber(version, key),
  );
  const ahead = statusNumber(version, "commitsAhead");
  const suffix = ahead > 0 ? `+${ahead}` : "";
  const dirty = version.dirty === true ? "-dirty" : "";
  return `v${numbers.join(".")}${suffix}${dirty}`;
}

function localeText(body: Record<string, unknown>) {
  const locale = statusText(body, "locale");
  if (!locale.startsWith("LOCALE_")) return locale.toLowerCase();
  return locale.slice("LOCALE_".length).toLowerCase().replace("_", "-");
}

const goodbyeReasons: Record<string, GoodbyeReason | undefined> = {
  GOODBYE_REASON_STOPPED: "stopped",
  GOODBYE_REASON_SLEEP: "sleep",
  GOODBYE_REASON_PIN_LOCKOUT: "pinLockout",
  GOODBYE_REASON_USB_SHARE: "usbShare",
  GOODBYE_REASON_OTA_HAND_OFF: "otaHandOff",
};

export function parseDeviceStatus(value: unknown): CompanionStatus {
  const status = expectRecord(value, "status");
  if (!isRecord(status.version)) {
    throw new Error("Companion device status version is not an object");
  }
  const hostname = status.hostname;
  if (typeof hostname !== "string" || hostname === "") {
    throw new Error(
      "Companion device status hostname is missing or not a non-empty string",
    );
  }
  return {
    version: versionText(status),
    hostname,
    locale: localeText(status),
  };
}

function parseCompanionEvent(message: unknown): CompanionEvent {
  const event = expectRecord(message, "watch event");
  if ("status" in event) {
    return {
      kind: "status",
      status: parseDeviceStatus(event.status),
    };
  }
  if ("keepAlive" in event) return { kind: "keepAlive" };
  if ("goodbye" in event) {
    const goodbye = expectRecord(event.goodbye, "goodbye");
    const code = statusText(goodbye, "reason");
    const reason = Object.hasOwn(goodbyeReasons, code)
      ? goodbyeReasons[code]
      : undefined;
    return { kind: "goodbye", reason: reason ?? "unspecified" };
  }
  throw new Error(
    "Companion watch event is not a status, keep-alive, or goodbye",
  );
}

export async function watchCompanion(
  onEvent: (event: CompanionEvent) => void,
  signal?: AbortSignal,
): Promise<void> {
  await postStream(
    null,
    watchUrl,
    {},
    (message) => {
      onEvent(parseCompanionEvent(message));
    },
    signal,
  );
}

const DEVICE_CHECK_TIMEOUT_MS = 3000;

/**
 * Queries the serving origin's `GetStatus` endpoint as a Cadmus device.
 * Resolves true only for a valid device status and false when the origin
 * answers as something else: a non-ok status below 500, another content type,
 * invalid JSON, or a status body that `parseDeviceStatus` rejects. Rejects when
 * there is no answer: a network error, abort, timeout, status 500 or above, or
 * a body read failure other than invalid JSON. An already aborted signal
 * rejects without a request. Relays `signal` through its own controller instead
 * of `AbortSignal.any`, which the supported Safari 16.4 and Firefox 111 lack.
 */
export async function probeDevice(signal: AbortSignal): Promise<boolean> {
  if (signal.aborted) {
    throw new DOMException("The operation was aborted.", "AbortError");
  }
  const controller = new AbortController();
  const abort = () => controller.abort();
  signal.addEventListener("abort", abort, { once: true });
  const timer = setTimeout(abort, DEVICE_CHECK_TIMEOUT_MS);
  try {
    const response = await fetch(statusUrl, {
      method: "POST",
      cache: "no-store",
      referrerPolicy: "no-referrer",
      headers: {
        "Content-Type": "application/json",
        "Connect-Protocol-Version": "1",
      },
      body: "{}",
      signal: controller.signal,
    });
    if (!response.ok) {
      if (response.status >= 500) {
        throw new Error(
          `Companion device status request failed with status ${response.status}`,
        );
      }
      return false;
    }
    const type = response.headers.get("content-type") ?? "";
    if (type.split(";")[0].trim().toLowerCase() !== "application/json") {
      return false;
    }
    let body: unknown;
    try {
      body = await response.json();
    } catch (error) {
      if (error instanceof SyntaxError) return false;
      throw error;
    }
    try {
      parseDeviceStatus(body);
    } catch {
      return false;
    }
    return true;
  } finally {
    clearTimeout(timer);
    signal.removeEventListener("abort", abort);
  }
}

/**
 * Reports whether the serving origin answers `GetStatus` as a Cadmus device.
 * Fails closed: any network, timeout, abort, HTTP, content-type, or parse
 * failure yields false.
 */
export async function isServedByDevice(signal: AbortSignal): Promise<boolean> {
  try {
    return await probeDevice(signal);
  } catch {
    return false;
  }
}

/**
 * Checks `token` against the device. One check per PIN and device session: a call
 * while one is pending, or after it settled in the same session, shares its outcome.
 */
export function checkPin(token: string): Promise<void> {
  const session = gateSession;
  if (lastPinCheck?.pin === token && lastPinCheck.session === session) {
    return lastPinCheck.outcome;
  }
  const check: PinCheck = {
    pin: token,
    session,
    outcome: Promise.resolve(),
    settled: false,
  };
  check.outcome = postJson(token, checkPinUrl, {}, true)
    .then(() => undefined)
    .finally(() => {
      check.settled = true;
    });
  lastPinCheck = check;
  return check.outcome;
}

export type LogKind = "run" | "launcher";
export type LogSeverity = "trace" | "debug" | "info" | "warn" | "error";
export type LogDirection = "forward" | "backward";

export type LogFile = {
  id: string;
  kind: LogKind;
  name: string;
  size: number;
  /** RFC 3339 modification time; empty when the device sent none. */
  modified: string;
  /** RFC 3339 run start; empty for Launcher logs. */
  started: string;
  current: boolean;
  runId: string;
};

export type LogFilter = {
  levels: LogSeverity[];
  targets: string[];
  hiddenTargets: string[];
  fields: FieldFilter[];
  text: string;
};

/** How a Field filter treats its Log field. */
export type FieldMatch = "is" | "isNot" | "present";

/** A rule that keeps or hides log lines by one Log field. */
export type FieldFilter = {
  key: string;
  match: FieldMatch;
  /** Empty for `present`. */
  value: string;
};

export type LogLine = {
  offset: number;
  text: string;
  /** Full line length in bytes when `text` was cut; 0 when it was not. */
  cutFrom: number;
};

export type LogPage = {
  lines: LogLine[];
  start: number;
  end: number;
  scannedTo: number;
  size: number;
  partial: boolean;
};

export type LogReadRequest = {
  logId: string;
  fromEnd: boolean;
  cursor: number;
  direction: LogDirection;
  limit: number;
  filter: LogFilter;
};

export type LogSummary = {
  targets: { target: string; lines: number }[];
  levels: { level: LogSeverity; lines: number }[];
  /** Log fields seen so far, most lines first. */
  fields: { key: string; lines: number }[];
  lines: number;
  firstTimestamp: string;
  lastTimestamp: string;
  scanned: number;
  size: number;
  done: boolean;
};

export type LogDownloadEvent = {
  read: number;
  total: number;
  data: ArrayBuffer;
  fileName: string;
};

const LOG_KINDS: Record<string, LogKind> = {
  LOG_KIND_RUN: "run",
  LOG_KIND_LAUNCHER: "launcher",
};

const LOG_LEVEL_NAMES: Record<LogSeverity, string> = {
  trace: "LOG_LEVEL_TRACE",
  debug: "LOG_LEVEL_DEBUG",
  info: "LOG_LEVEL_INFO",
  warn: "LOG_LEVEL_WARN",
  error: "LOG_LEVEL_ERROR",
};

const LOG_LEVEL_SEVERITIES: Record<string, LogSeverity> = {
  LOG_LEVEL_TRACE: "trace",
  LOG_LEVEL_DEBUG: "debug",
  LOG_LEVEL_INFO: "info",
  LOG_LEVEL_WARN: "warn",
  LOG_LEVEL_ERROR: "error",
};

const FIELD_MATCH_NAMES: Record<FieldMatch, string> = {
  is: "FIELD_MATCH_IS",
  isNot: "FIELD_MATCH_IS_NOT",
  present: "FIELD_MATCH_PRESENT",
};

export function companionErrorCode(error: unknown): string | undefined {
  if (typeof error !== "object" || error === null || !("code" in error)) {
    return undefined;
  }
  return typeof error.code === "string" ? error.code : undefined;
}

function expectRecord(value: unknown, what: string): Record<string, unknown> {
  if (!isRecord(value)) {
    throw new Error(`Companion logs response ${what} is not an object`);
  }
  return value;
}

function uint64Field(record: Record<string, unknown>, key: string): number {
  const value = record[key];
  if (value === undefined) return 0;
  const parsed =
    typeof value === "number"
      ? value
      : typeof value === "string" && /^\d+$/.test(value)
        ? Number(value)
        : Number.NaN;
  if (!Number.isSafeInteger(parsed) || parsed < 0) {
    throw new Error(
      `Companion logs response ${key} is ${JSON.stringify(value)}; expected an unsigned integer`,
    );
  }
  return parsed;
}

function textField(record: Record<string, unknown>, key: string): string {
  const value = record[key];
  if (value === undefined) return "";
  if (typeof value !== "string") {
    throw new Error(
      `Companion logs response ${key} is ${JSON.stringify(value)}; expected a string`,
    );
  }
  return value;
}

function boolField(record: Record<string, unknown>, key: string): boolean {
  const value = record[key];
  if (value === undefined) return false;
  if (typeof value !== "boolean") {
    throw new Error(
      `Companion logs response ${key} is ${JSON.stringify(value)}; expected a boolean`,
    );
  }
  return value;
}

function listField(record: Record<string, unknown>, key: string): unknown[] {
  const value = record[key];
  if (value === undefined) return [];
  if (!Array.isArray(value)) {
    throw new Error(
      `Companion logs response ${key} is ${JSON.stringify(value)}; expected a list`,
    );
  }
  return value;
}

function enumField<T>(
  record: Record<string, unknown>,
  key: string,
  names: Record<string, T>,
): T | null {
  const value = record[key];
  if (
    value === undefined ||
    (typeof value === "string" && value.endsWith("_UNSPECIFIED"))
  ) {
    return null;
  }
  if (typeof value === "string" && Object.hasOwn(names, value)) {
    return names[value];
  }
  throw new Error(
    `Companion logs response ${key} is ${JSON.stringify(value)}; expected one of ${Object.keys(names).join(", ")}`,
  );
}

function parseLogFile(value: unknown): LogFile {
  const record = expectRecord(value, "log");
  const kind = enumField(record, "kind", LOG_KINDS);
  if (kind === null) {
    throw new Error("Companion logs response log has no kind");
  }
  return {
    id: textField(record, "id"),
    kind,
    name: textField(record, "name"),
    size: uint64Field(record, "size"),
    modified: textField(record, "modified"),
    started: textField(record, "started"),
    current: boolField(record, "current"),
    runId: textField(record, "runId"),
  };
}

function parseLogLine(value: unknown): LogLine {
  const record = expectRecord(value, "line");
  return {
    offset: uint64Field(record, "offset"),
    text: textField(record, "text"),
    cutFrom: uint64Field(record, "cutFrom"),
  };
}

function parseLogPage(value: unknown): LogPage {
  const record = expectRecord(value, "page");
  return {
    lines: listField(record, "lines").map(parseLogLine),
    start: uint64Field(record, "start"),
    end: uint64Field(record, "end"),
    scannedTo: uint64Field(record, "scannedTo"),
    size: uint64Field(record, "size"),
    partial: boolField(record, "partial"),
  };
}

function parseLogSummary(value: unknown): LogSummary {
  const record = expectRecord(value, "summary");
  return {
    targets: listField(record, "targets").map((entry) => {
      const target = expectRecord(entry, "target count");
      return {
        target: textField(target, "target"),
        lines: uint64Field(target, "lines"),
      };
    }),
    levels: listField(record, "levels").map((entry) => {
      const level = expectRecord(entry, "level count");
      const name = enumField(level, "level", LOG_LEVEL_SEVERITIES);
      if (name === null) {
        throw new Error("Companion logs response level count has no level");
      }
      return { level: name, lines: uint64Field(level, "lines") };
    }),
    fields: listField(record, "fields").map((entry) => {
      const field = expectRecord(entry, "field count");
      return {
        key: textField(field, "key"),
        lines: uint64Field(field, "lines"),
      };
    }),
    lines: uint64Field(record, "lines"),
    firstTimestamp: textField(record, "firstTimestamp"),
    lastTimestamp: textField(record, "lastTimestamp"),
    scanned: uint64Field(record, "scanned"),
    size: uint64Field(record, "size"),
    done: boolField(record, "done"),
  };
}

function parseDownloadEvent(value: unknown): LogDownloadEvent {
  const record = expectRecord(value, "download event");
  return {
    read: uint64Field(record, "read"),
    total: uint64Field(record, "total"),
    data: decodeBase64(textField(record, "data")),
    fileName: textField(record, "fileName"),
  };
}

async function postStream(
  token: string | null,
  url: string,
  body: unknown,
  onMessage: (message: unknown) => void,
  signal?: AbortSignal,
): Promise<void> {
  const send = async () => {
    const response = await fetch(url, {
      method: "POST",
      cache: "no-store",
      referrerPolicy: "no-referrer",
      headers: {
        ...(token === null ? {} : { Authorization: `Bearer ${token}` }),
        "Content-Type": CONNECT_STREAM_TYPE,
        "Connect-Protocol-Version": "1",
      },
      body: connectFrame(JSON.stringify(body)),
      signal,
    });
    if (!response.ok) throw await requestError(response);
    const type = response.headers.get("content-type") ?? "";
    if (!type.startsWith(CONNECT_STREAM_TYPE)) {
      throw new Error(
        `Companion stream response content type is ${type}; expected ${CONNECT_STREAM_TYPE} frames`,
      );
    }
    await readConnectMessages(response, onMessage);
  };
  if (token === null) return send();
  return withPin(token, false, send, signal);
}

export async function listLogs(token: string): Promise<LogFile[]> {
  const body = expectRecord(await postJson(token, logsListUrl, {}), "list");
  return listField(body, "logs").map(parseLogFile);
}

export async function readLogPage(
  token: string,
  request: LogReadRequest,
  signal?: AbortSignal,
): Promise<LogPage> {
  return parseLogPage(
    await postJson(
      token,
      logsReadUrl,
      {
        logId: request.logId,
        fromEnd: request.fromEnd,
        cursor: request.cursor,
        direction:
          request.direction === "forward"
            ? "READ_DIRECTION_FORWARD"
            : "READ_DIRECTION_BACKWARD",
        limit: request.limit,
        filter: {
          levels: request.filter.levels.map((level) => LOG_LEVEL_NAMES[level]),
          targets: request.filter.targets,
          text: request.filter.text,
          fields: request.filter.fields.map((field) => ({
            key: field.key,
            match: FIELD_MATCH_NAMES[field.match],
            value: field.value,
          })),
          hiddenTargets: request.filter.hiddenTargets,
        },
      },
      false,
      signal,
    ),
  );
}

export async function summarizeLog(
  token: string,
  logId: string,
  onSummary: (summary: LogSummary) => void,
  signal?: AbortSignal,
): Promise<void> {
  await postStream(
    token,
    logsSummarizeUrl,
    { logId },
    (message) => onSummary(parseLogSummary(message)),
    signal,
  );
}

export async function downloadLogs(
  token: string,
  logIds: string[],
  onEvent: (event: LogDownloadEvent) => void,
  signal?: AbortSignal,
): Promise<void> {
  await postStream(
    token,
    logsDownloadUrl,
    { logIds },
    (message) => onEvent(parseDownloadEvent(message)),
    signal,
  );
}

export type OtaBuildState =
  "ready" | "building" | "failed" | "none" | "unspecified";
export type OtaNoBuildReason =
  "skipped" | "expired" | "waiting" | "unspecified";
export type OtaComparison =
  "newer" | "equal" | "older" | "incomparable" | "unspecified";
export type OtaPullRequestState = "open" | "closed" | "merged" | "unspecified";
export type OtaSignInState =
  "signedOut" | "pending" | "signedIn" | "expired" | "failed" | "unspecified";
export type OtaInstallResult =
  | "ok"
  | "batteryTooLow"
  | "otaRunning"
  | "buildUnavailable"
  | "insufficientSpace"
  | "unspecified";

export type OtaBuildStatus = {
  state: OtaBuildState;
  runId: number;
  stepsDone: number;
  stepsTotal: number;
  /** RFC 3339 start of the Kobo build; empty when it has not started. */
  started: string;
  /** RFC 3339 end of the Kobo build; empty while it runs. */
  finished: string;
  reason: OtaNoBuildReason;
};

export type OtaBuild = {
  runId: number;
  headSha: string;
  finished: string;
};

export type OtaStableRelease = {
  tag: string;
  comparison: OtaComparison;
};

export type OtaMainBranch = {
  headSha: string;
  commit: string;
  status: OtaBuildStatus;
  latestReady: OtaBuild | null;
};

export type OtaOverview = {
  installedVersion: string;
  signedIn: boolean;
  stable: OtaStableRelease | null;
  mainBranch: OtaMainBranch | null;
};

export type OtaPullRequest = {
  number: number;
  title: string;
  author: string;
  fork: boolean;
  draft: boolean;
  state: OtaPullRequestState;
  updated: string;
  headSha: string;
  description: string;
  url: string;
  /** `unspecified` from `getOtaPullRequest`; the page sets it from `getOtaBuildStatus`. */
  status: OtaBuildStatus;
};

export type OtaPullRequestList = {
  pullRequests: OtaPullRequest[];
  hasMore: boolean;
};

export type OtaSignIn = {
  state: OtaSignInState;
  userCode: string;
  verificationUri: string;
  expiresAt: string;
  message: string;
};

export type OtaInstallTarget =
  | { kind: "stable"; tag: string }
  | { kind: "pullRequest"; number: number; runId: number; headSha: string }
  | { kind: "mainBranch"; runId: number; headSha: string };

export type OtaInstallResponse = {
  result: OtaInstallResult;
  requiredBytes: number;
  availableBytes: number;
};

const OTA_BUILD_STATES: Record<string, OtaBuildState> = {
  BUILD_STATE_READY: "ready",
  BUILD_STATE_BUILDING: "building",
  BUILD_STATE_FAILED: "failed",
  BUILD_STATE_NONE: "none",
};

const OTA_NO_BUILD_REASONS: Record<string, OtaNoBuildReason> = {
  NO_BUILD_REASON_SKIPPED: "skipped",
  NO_BUILD_REASON_EXPIRED: "expired",
  NO_BUILD_REASON_WAITING: "waiting",
};

const OTA_COMPARISONS: Record<string, OtaComparison> = {
  COMPARISON_NEWER: "newer",
  COMPARISON_EQUAL: "equal",
  COMPARISON_OLDER: "older",
  COMPARISON_INCOMPARABLE: "incomparable",
};

const OTA_PULL_REQUEST_STATES: Record<string, OtaPullRequestState> = {
  PULL_REQUEST_STATE_OPEN: "open",
  PULL_REQUEST_STATE_CLOSED: "closed",
  PULL_REQUEST_STATE_MERGED: "merged",
};

const OTA_SIGN_IN_STATES: Record<string, OtaSignInState> = {
  SIGN_IN_STATE_SIGNED_OUT: "signedOut",
  SIGN_IN_STATE_PENDING: "pending",
  SIGN_IN_STATE_SIGNED_IN: "signedIn",
  SIGN_IN_STATE_EXPIRED: "expired",
  SIGN_IN_STATE_FAILED: "failed",
};

const OTA_INSTALL_RESULTS: Record<string, OtaInstallResult> = {
  INSTALL_RESULT_OK: "ok",
  INSTALL_RESULT_BATTERY_TOO_LOW: "batteryTooLow",
  INSTALL_RESULT_OTA_RUNNING: "otaRunning",
  INSTALL_RESULT_BUILD_UNAVAILABLE: "buildUnavailable",
  INSTALL_RESULT_INSUFFICIENT_SPACE: "insufficientSpace",
};

function otaRecord(value: unknown): Record<string, unknown> {
  return isRecord(value) ? value : {};
}

function otaRecordField(
  record: Record<string, unknown>,
  key: string,
): Record<string, unknown> | null {
  return isRecord(record[key]) ? record[key] : null;
}

function otaString(record: Record<string, unknown>, key: string): string {
  return typeof record[key] === "string" ? record[key] : "";
}

function otaBool(record: Record<string, unknown>, key: string): boolean {
  return record[key] === true;
}

function otaNumber(record: Record<string, unknown>, key: string): number {
  const value = record[key];
  if (typeof value === "number" && Number.isSafeInteger(value) && value >= 0) {
    return value;
  }
  if (typeof value === "string" && /^\d+$/.test(value)) {
    const parsed = Number(value);
    if (Number.isSafeInteger(parsed)) return parsed;
  }
  return 0;
}

function otaList(record: Record<string, unknown>, key: string): unknown[] {
  const value = record[key];
  return Array.isArray(value) ? value : [];
}

function otaEnum<T>(value: unknown, names: Record<string, T>): T | null {
  return typeof value === "string" && Object.hasOwn(names, value)
    ? names[value]
    : null;
}

export function parseOtaBuildStatus(value: unknown): OtaBuildStatus {
  const record = otaRecord(value);
  return {
    state: otaEnum(record.state, OTA_BUILD_STATES) ?? "unspecified",
    runId: otaNumber(record, "runId"),
    stepsDone: otaNumber(record, "stepsDone"),
    stepsTotal: otaNumber(record, "stepsTotal"),
    started: otaString(record, "started"),
    finished: otaString(record, "finished"),
    reason: otaEnum(record.reason, OTA_NO_BUILD_REASONS) ?? "unspecified",
  };
}

export function parseOtaBuild(value: unknown): OtaBuild {
  const record = otaRecord(value);
  return {
    runId: otaNumber(record, "runId"),
    headSha: otaString(record, "headSha"),
    finished: otaString(record, "finished"),
  };
}

export function parseOtaStableRelease(value: unknown): OtaStableRelease {
  const record = otaRecord(value);
  return {
    tag: otaString(record, "tag"),
    comparison: otaEnum(record.comparison, OTA_COMPARISONS) ?? "unspecified",
  };
}

export function parseOtaMainBranch(value: unknown): OtaMainBranch {
  const record = otaRecord(value);
  const latestReady = otaRecordField(record, "latestReady");
  return {
    headSha: otaString(record, "headSha"),
    commit: otaString(record, "commit"),
    status: parseOtaBuildStatus(record.status),
    latestReady: latestReady ? parseOtaBuild(latestReady) : null,
  };
}

export function parseOtaOverview(value: unknown): OtaOverview {
  const record = otaRecord(value);
  const stable = otaRecordField(record, "stable");
  const mainBranch = otaRecordField(record, "mainBranch");
  return {
    installedVersion: otaString(record, "installedVersion"),
    signedIn: otaBool(record, "signedIn"),
    stable: stable ? parseOtaStableRelease(stable) : null,
    mainBranch: mainBranch ? parseOtaMainBranch(mainBranch) : null,
  };
}

export function parseOtaPullRequest(value: unknown): OtaPullRequest {
  const record = otaRecord(value);
  return {
    number: otaNumber(record, "number"),
    title: otaString(record, "title"),
    author: otaString(record, "author"),
    fork: otaBool(record, "fork"),
    draft: otaBool(record, "draft"),
    state: otaEnum(record.state, OTA_PULL_REQUEST_STATES) ?? "unspecified",
    updated: otaString(record, "updated"),
    headSha: otaString(record, "headSha"),
    description: otaString(record, "description"),
    url: otaString(record, "url"),
    status: parseOtaBuildStatus(undefined),
  };
}

export function parseOtaPullRequestList(value: unknown): OtaPullRequestList {
  const record = otaRecord(value);
  return {
    pullRequests: otaList(record, "pullRequests").map(parseOtaPullRequest),
    hasMore: otaBool(record, "hasMore"),
  };
}

export function parseOtaSignIn(value: unknown): OtaSignIn {
  const record = otaRecord(value);
  return {
    state: otaEnum(record.state, OTA_SIGN_IN_STATES) ?? "unspecified",
    userCode: otaString(record, "userCode"),
    verificationUri: otaString(record, "verificationUri"),
    expiresAt: otaString(record, "expiresAt"),
    message: otaString(record, "message"),
  };
}

export function parseOtaInstallResponse(value: unknown): OtaInstallResponse {
  const record = otaRecord(value);
  return {
    result: otaEnum(record.result, OTA_INSTALL_RESULTS) ?? "unspecified",
    requiredBytes: otaNumber(record, "requiredBytes"),
    availableBytes: otaNumber(record, "availableBytes"),
  };
}

function otaInstallBody(target: OtaInstallTarget): Record<string, unknown> {
  switch (target.kind) {
    case "stable":
      return { stable: { tag: target.tag } };
    case "pullRequest":
      return {
        pullRequest: {
          number: target.number,
          runId: target.runId,
          headSha: target.headSha,
        },
      };
    case "mainBranch":
      return {
        mainBranch: { runId: target.runId, headSha: target.headSha },
      };
  }
}

export async function getOtaOverview(token: string): Promise<OtaOverview> {
  return parseOtaOverview(await postJson(token, otaOverviewUrl, {}));
}

export async function listOtaPullRequests(
  token: string,
  page: number,
): Promise<OtaPullRequestList> {
  return parseOtaPullRequestList(
    await postJson(token, otaListPullRequestsUrl, { page }),
  );
}

export async function getOtaBuildStatus(
  token: string,
  number: number,
  headSha: string,
  force = false,
): Promise<OtaBuildStatus> {
  return parseOtaBuildStatus(
    await postJson(token, otaGetBuildStatusUrl, {
      number,
      headSha,
      forceRenewCache: force,
    }),
  );
}

export async function getOtaPullRequest(
  token: string,
  number: number,
): Promise<OtaPullRequest> {
  return parseOtaPullRequest(
    await postJson(token, otaGetPullRequestUrl, { number }),
  );
}

export async function startOtaSignIn(token: string): Promise<OtaSignIn> {
  return parseOtaSignIn(await postJson(token, otaStartSignInUrl, {}));
}

export async function getOtaSignIn(token: string): Promise<OtaSignIn> {
  return parseOtaSignIn(await postJson(token, otaGetSignInUrl, {}));
}

export async function installOta(
  token: string,
  target: OtaInstallTarget,
): Promise<OtaInstallResponse> {
  return parseOtaInstallResponse(
    await postJson(token, otaInstallUrl, otaInstallBody(target)),
  );
}

export type DictionarySource =
  "unspecified" | "readerDictMonolingual" | "manual" | "readerDictPaid";
export type DictionaryKind =
  "unspecified" | "monolingual" | "bilingual" | "universal";
export type InstallPhase =
  "unspecified" | "queued" | "downloading" | "unpacking" | "failed";
export type InstallFailure =
  | "unspecified"
  | "download"
  | "damaged"
  | "insufficientSpace"
  | "storage"
  | "notIncluded"
  | "licenseRejected";

export type IndexProgress = {
  indexed: number;
  total: number;
};

export type Price = {
  /** Amount in the smallest unit of its currency. */
  cents: number;
  /** ISO 4217 currency code. */
  currency: string;
};

export type InstalledDictionary = {
  id: string;
  source: DictionarySource;
  /** Name on the e-reader's lookup screen; empty when unknown. */
  label: string;
  /** Empty when unknown, or for a Universal dictionary. */
  fromLanguage: string;
  toLanguage: string;
  version: string;
  /** Set when the source offers another version. */
  availableVersion: string;
  /** RFC 3339 date of the installed file; empty when unknown. */
  fileDate: string;
  /** RFC 3339 date of the offered file; empty when unknown or no update. */
  availableFileDate: string;
  /** Set when the source offers an update, including one with the same version. */
  updateAvailable: boolean;
  sizeBytes: number;
  etymologies: boolean;
  /** Set until every word is indexed. */
  indexing: IndexProgress | null;
  /** Unspecified for a Manually added dictionary. */
  kind: DictionaryKind;
};

export type DictionaryInstall = {
  id: string;
  phase: InstallPhase;
  etymologies: boolean;
  downloadedBytes: number;
  /** Zero until known. */
  totalBytes: number;
  /** Set while `phase` is `failed`. */
  failure: InstallFailure;
};

export type SourceStatus = {
  source: DictionarySource;
  /** RFC 3339 time of the last successful check; empty when never loaded. */
  checked: string;
  /** The latest check in this Companion session failed. */
  failed: boolean;
};

export type DictionariesOverview = {
  installed: InstalledDictionary[];
  installs: DictionaryInstall[];
  sources: SourceStatus[];
};

export type AvailableDictionary = {
  id: string;
  source: DictionarySource;
  /** Empty when unknown, or for a Universal dictionary. */
  fromLanguage: string;
  toLanguage: string;
  headwords: number;
  version: string;
  /** RFC 3339 release time; empty when unknown. */
  released: string;
  offersEtymologies: boolean;
  website: string;
  /** Licence name published with the dictionary. */
  licence: string;
  /** Unspecified when unknown. */
  kind: DictionaryKind;
  /** Unset when free or unknown. */
  price?: Price;
};

export type InstallOption = {
  etymologies: boolean;
  /** Zero when unknown. */
  downloadBytes: number;
};

const DICTIONARY_SOURCES: Record<string, DictionarySource> = {
  DICTIONARY_SOURCE_READER_DICT_MONOLINGUAL: "readerDictMonolingual",
  DICTIONARY_SOURCE_MANUAL: "manual",
  DICTIONARY_SOURCE_READER_DICT_PAID: "readerDictPaid",
};

const DICTIONARY_KINDS: Record<string, DictionaryKind> = {
  DICTIONARY_KIND_MONOLINGUAL: "monolingual",
  DICTIONARY_KIND_BILINGUAL: "bilingual",
  DICTIONARY_KIND_UNIVERSAL: "universal",
};

const INSTALL_PHASES: Record<string, InstallPhase> = {
  INSTALL_PHASE_QUEUED: "queued",
  INSTALL_PHASE_DOWNLOADING: "downloading",
  INSTALL_PHASE_UNPACKING: "unpacking",
  INSTALL_PHASE_FAILED: "failed",
};

const INSTALL_FAILURES: Record<string, InstallFailure> = {
  INSTALL_FAILURE_DOWNLOAD: "download",
  INSTALL_FAILURE_DAMAGED: "damaged",
  INSTALL_FAILURE_INSUFFICIENT_SPACE: "insufficientSpace",
  INSTALL_FAILURE_STORAGE: "storage",
  INSTALL_FAILURE_NOT_INCLUDED: "notIncluded",
  INSTALL_FAILURE_LICENSE_REJECTED: "licenseRejected",
};

function dictError(
  path: string,
  key: string,
  value: unknown,
  expected: string,
): Error {
  return new Error(
    `Companion dictionaries response ${path} field ${key} is ${JSON.stringify(value)}; expected ${expected}`,
  );
}

export function dictRecord(
  value: unknown,
  path: string,
): Record<string, unknown> {
  if (!isRecord(value)) {
    throw new Error(`Companion dictionaries response ${path} is not an object`);
  }
  return value;
}

export function dictString(
  record: Record<string, unknown>,
  key: string,
  path: string,
): string {
  const value = record[key];
  if (value === undefined) return "";
  if (typeof value !== "string") throw dictError(path, key, value, "a string");
  return value;
}

export function dictBool(
  record: Record<string, unknown>,
  key: string,
  path: string,
): boolean {
  const value = record[key];
  if (value === undefined) return false;
  if (typeof value !== "boolean") {
    throw dictError(path, key, value, "a boolean");
  }
  return value;
}

export function dictUint64(
  record: Record<string, unknown>,
  key: string,
  path: string,
): number {
  const value = record[key];
  if (value === undefined) return 0;
  const parsed =
    typeof value === "number"
      ? value
      : typeof value === "string" && /^\d+$/.test(value)
        ? Number(value)
        : Number.NaN;
  if (!Number.isSafeInteger(parsed) || parsed < 0) {
    throw dictError(path, key, value, "an unsigned integer");
  }
  return parsed;
}

export function dictList<T>(
  record: Record<string, unknown>,
  key: string,
  path: string,
  item: (value: unknown) => T,
): T[] {
  const value = record[key];
  if (value === undefined) return [];
  if (!Array.isArray(value)) throw dictError(path, key, value, "a list");
  return value.map((entry: unknown) => item(entry));
}

export function dictMessage(
  record: Record<string, unknown>,
  key: string,
  path: string,
): Record<string, unknown> | null {
  const value = record[key];
  if (value === undefined || value === null) return null;
  if (!isRecord(value)) throw dictError(path, key, value, "an object");
  return value;
}

/**
 * Enums are forward compatible: an unknown value means the page cannot act on
 * it, so it reads as unspecified instead of failing the whole response.
 */
export function dictEnum<T extends string>(
  record: Record<string, unknown>,
  key: string,
  path: string,
  names: Record<string, T>,
): T {
  const value = record[key];
  if (value === undefined || value === null) return "unspecified" as T;
  if (typeof value !== "string") {
    throw dictError(path, key, value, "an enum name");
  }
  return Object.hasOwn(names, value) ? names[value] : ("unspecified" as T);
}

export function parseIndexProgress(value: unknown): IndexProgress {
  const record = dictRecord(value, "index progress");
  return {
    indexed: dictUint64(record, "indexed", "index progress"),
    total: dictUint64(record, "total", "index progress"),
  };
}

export function parseInstalledDictionary(value: unknown): InstalledDictionary {
  const record = dictRecord(value, "installed dictionary");
  const path = "installed dictionary";
  const indexing = dictMessage(record, "indexing", path);
  return {
    id: dictString(record, "id", path),
    source: dictEnum(record, "source", path, DICTIONARY_SOURCES),
    label: dictString(record, "label", path),
    fromLanguage: dictString(record, "fromLanguage", path),
    toLanguage: dictString(record, "toLanguage", path),
    version: dictString(record, "version", path),
    availableVersion: dictString(record, "availableVersion", path),
    fileDate: dictString(record, "fileDate", path),
    availableFileDate: dictString(record, "availableFileDate", path),
    updateAvailable: dictBool(record, "updateAvailable", path),
    sizeBytes: dictUint64(record, "sizeBytes", path),
    etymologies: dictBool(record, "etymologies", path),
    indexing: indexing ? parseIndexProgress(indexing) : null,
    kind: dictEnum(record, "kind", path, DICTIONARY_KINDS),
  };
}

export function parseDictionaryInstall(value: unknown): DictionaryInstall {
  const record = dictRecord(value, "install");
  const path = "install";
  return {
    id: dictString(record, "id", path),
    phase: dictEnum(record, "phase", path, INSTALL_PHASES),
    etymologies: dictBool(record, "etymologies", path),
    downloadedBytes: dictUint64(record, "downloadedBytes", path),
    totalBytes: dictUint64(record, "totalBytes", path),
    failure: dictEnum(record, "failure", path, INSTALL_FAILURES),
  };
}

export function parseSourceStatus(value: unknown): SourceStatus {
  const record = dictRecord(value, "source status");
  const path = "source status";
  return {
    source: dictEnum(record, "source", path, DICTIONARY_SOURCES),
    checked: dictString(record, "checked", path),
    failed: dictBool(record, "failed", path),
  };
}

export function parseDictionariesOverview(
  value: unknown,
): DictionariesOverview {
  const record = dictRecord(value, "overview");
  const path = "overview";
  return {
    installed: dictList(record, "installed", path, parseInstalledDictionary),
    installs: dictList(record, "installs", path, parseDictionaryInstall),
    sources: dictList(record, "sources", path, parseSourceStatus),
  };
}

export function parseAvailableDictionary(value: unknown): AvailableDictionary {
  const record = dictRecord(value, "available dictionary");
  const path = "available dictionary";
  const price = dictMessage(record, "price", path);
  return {
    id: dictString(record, "id", path),
    source: dictEnum(record, "source", path, DICTIONARY_SOURCES),
    fromLanguage: dictString(record, "fromLanguage", path),
    toLanguage: dictString(record, "toLanguage", path),
    headwords: dictUint64(record, "headwords", path),
    version: dictString(record, "version", path),
    released: dictString(record, "released", path),
    offersEtymologies: dictBool(record, "offersEtymologies", path),
    website: dictString(record, "website", path),
    licence: dictString(record, "licence", path),
    kind: dictEnum(record, "kind", path, DICTIONARY_KINDS),
    ...(price
      ? {
          price: {
            cents: dictUint64(price, "cents", "price"),
            currency: dictString(price, "currency", "price"),
          },
        }
      : {}),
  };
}

export function parseAvailableDictionaries(value: unknown): {
  dictionaries: AvailableDictionary[];
} {
  const record = dictRecord(value, "available dictionaries");
  return {
    dictionaries: dictList(
      record,
      "dictionaries",
      "available dictionaries",
      parseAvailableDictionary,
    ),
  };
}

export function parseInstallOption(value: unknown): InstallOption {
  const record = dictRecord(value, "install option");
  const path = "install option";
  return {
    etymologies: dictBool(record, "etymologies", path),
    downloadBytes: dictUint64(record, "downloadBytes", path),
  };
}

export function parseInstallOptions(value: unknown): {
  options: InstallOption[];
} {
  const record = dictRecord(value, "install options");
  return {
    options: dictList(record, "options", "install options", parseInstallOption),
  };
}

export async function getDictionariesOverview(
  token: string,
): Promise<DictionariesOverview> {
  return parseDictionariesOverview(
    await postJson(token, dictionariesUrl("GetOverview"), {}),
  );
}

export async function listAvailableDictionaries(
  token: string,
): Promise<AvailableDictionary[]> {
  return parseAvailableDictionaries(
    await postJson(token, dictionariesUrl("ListAvailable"), {}),
  ).dictionaries;
}

export async function refreshDictionaries(
  token: string,
  onlyIfDue: boolean,
): Promise<DictionariesOverview> {
  return parseDictionariesOverview(
    await postJson(token, dictionariesUrl("Refresh"), { onlyIfDue }),
  );
}

export async function getInstallOptions(
  token: string,
  id: string,
): Promise<InstallOption[]> {
  return parseInstallOptions(
    await postJson(token, dictionariesUrl("GetInstallOptions"), { id }),
  ).options;
}

export async function installDictionary(
  token: string,
  id: string,
  etymologies: boolean,
): Promise<DictionariesOverview> {
  return parseDictionariesOverview(
    await postJson(token, dictionariesUrl("Install"), { id, etymologies }),
  );
}

export async function cancelInstall(
  token: string,
  id: string,
): Promise<DictionariesOverview> {
  return parseDictionariesOverview(
    await postJson(token, dictionariesUrl("Cancel"), { id }),
  );
}

export async function deleteDictionary(
  token: string,
  id: string,
): Promise<DictionariesOverview> {
  return parseDictionariesOverview(
    await postJson(token, dictionariesUrl("Delete"), { id }),
  );
}
