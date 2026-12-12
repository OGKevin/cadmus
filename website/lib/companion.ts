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
const statusUrl = "/cadmus.api.shared.v1.Status/GetStatus";
const listDirectoryUrl = "/cadmus.api.shared.v1.FileOps/ListDirectory";
const getFileUrl = "/cadmus.api.shared.v1.FileOps/GetFile";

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
    throw new Error("Companion file response is invalid");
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
      "Companion file response frame is not JSON; expected application/connect+json frames",
    );
  }
}

function connectStreamError(error: Record<string, unknown>): Error {
  const code = typeof error.code === "string" ? error.code : "unknown";
  const message = typeof error.message === "string" ? error.message : code;
  return Object.assign(
    new Error(`Companion request failed: ${code}: ${message}`),
    { status: code === "unauthenticated" ? 401 : 500 },
  );
}

async function readConnectMessages(
  response: Response,
  onMessage: (message: unknown) => void,
): Promise<void> {
  const body = response.body;
  if (!body) {
    throw new Error("Companion file response is empty");
  }
  const reader = body.getReader();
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
          `Companion file response frame flag ${flags} is not a JSON message frame; expected 0 or 2`,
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
    "Companion file response ended without an end-of-stream frame; expected application/connect+json frames",
  );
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
  return Object.assign(new Error(message), { status: response.status });
}

async function postJson(
  token: string,
  url: string,
  body: unknown,
): Promise<unknown> {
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
  });
  if (!response.ok) throw await requestError(response);
  const text = await response.text();
  if (!text) return {};
  return JSON.parse(text) as unknown;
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

export async function getFile(token: string, path: string): Promise<Blob> {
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
}

export type CompanionStatus = {
  version: string;
  hostname: string;
  locale: string;
};

export type CompanionProbe =
  ({ state: "up" } & CompanionStatus) | { state: "down" } | { state: "absent" };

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

export async function probeCompanion(): Promise<CompanionProbe> {
  const response = await fetch(statusUrl, {
    method: "POST",
    cache: "no-store",
    referrerPolicy: "no-referrer",
    headers: {
      "Content-Type": "application/json",
      "Connect-Protocol-Version": "1",
    },
    body: "{}",
  });
  const body: unknown = await response.json().catch(() => null);
  if (response.status === 503 && isRecord(body) && body.companion === "down") {
    return { state: "down" };
  }
  const version = isRecord(body) ? versionText(body) : "";
  if (!response.ok || !isRecord(body) || !version) {
    return { state: "absent" };
  }
  return {
    state: "up",
    version,
    hostname: statusText(body, "hostname"),
    locale: localeText(body),
  };
}
