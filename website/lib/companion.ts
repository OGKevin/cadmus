export type SettingChoice = {
  selected: string;
  options: { id: string; label: string }[];
};

export type RefreshRateByKind = {
  extension: string;
  regular: number;
  inverted: number;
};

export type RefreshRateValue = {
  regular: number;
  inverted: number;
  byKind: RefreshRateByKind[];
  available: string[];
};

export type CheckItem = {
  id: string;
  label: string;
  on: boolean;
};

export type ChecksValue = {
  items: CheckItem[];
};

export type PathValue = {
  path: string;
};

export type LibraryValue = {
  name: string;
  path: PathValue;
  finished: SettingChoice;
  remove?: boolean;
};

export type SettingInput =
  boolean | string | RefreshRateValue | ChecksValue | PathValue | LibraryValue;

export type TextMode =
  "text" | "integer" | "number" | "hostname" | "coordinates";
export type ProtoSettingId = {
  kind: string;
  index?: number;
  key?: string;
};

export type Setting = {
  id: string;
  protoId: ProtoSettingId;
  label: string;
} & (
  | { kind: "toggle"; toggle: boolean }
  | { kind: "choice"; choice: SettingChoice }
  | { kind: "text"; mode: TextMode; text: string }
  | { kind: "refreshRate"; refreshRate: RefreshRateValue }
  | { kind: "checks"; items: CheckItem[] }
  | { kind: "path"; path: string }
  | { kind: "library"; library: LibraryValue }
);

export type Category = {
  id: string;
  label: string;
  settings: Setting[];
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

const HIDDEN_SETTING_IDS = new Set(["ForceFullImport"]);
const SETTING_KIND_PREFIX = "SETTING_IDENTITY_KIND_";
const CATEGORY_ID_PREFIX = "CATEGORY_ID_";

const listUrl = "/cadmus.api.shared.v1.Settings/List";
const updateUrl = "/cadmus.api.shared.v1.Settings/Update";
const addLibraryUrl = "/cadmus.api.shared.v1.Settings/AddLibrary";
const removeLibraryUrl = "/cadmus.api.shared.v1.Settings/RemoveLibrary";
const watchUrl = "/cadmus.api.public.v1.Status/Watch";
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

export function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

const KNOWN_SETTING_KINDS: Record<string, true> = {
  SETTING_IDENTITY_KIND_KEYBOARD_LAYOUT: true,
  SETTING_IDENTITY_KIND_LOCALE: true,
  SETTING_IDENTITY_KIND_AUTO_SUSPEND: true,
  SETTING_IDENTITY_KIND_WIFI_IDLE_TIMEOUT: true,
  SETTING_IDENTITY_KIND_AUTO_POWER_OFF: true,
  SETTING_IDENTITY_KIND_SLEEP_COVER: true,
  SETTING_IDENTITY_KIND_AUTO_SHARE: true,
  SETTING_IDENTITY_KIND_AUTO_TIME: true,
  SETTING_IDENTITY_KIND_NTP_SERVER: true,
  SETTING_IDENTITY_KIND_AUTO_FRONTLIGHT: true,
  SETTING_IDENTITY_KIND_AUTO_FRONTLIGHT_BRIGHTNESS: true,
  SETTING_IDENTITY_KIND_AUTO_FRONTLIGHT_MANUAL_COORDINATES: true,
  SETTING_IDENTITY_KIND_BUTTON_SCHEME: true,
  SETTING_IDENTITY_KIND_LOGGING_ENABLED: true,
  SETTING_IDENTITY_KIND_FONT_FAMILY: true,
  SETTING_IDENTITY_KIND_FINISHED_ACTION: true,
  SETTING_IDENTITY_KIND_LIBRARY_INFO: true,
  SETTING_IDENTITY_KIND_LIBRARY_NAME: true,
  SETTING_IDENTITY_KIND_LIBRARY_PATH: true,
  SETTING_IDENTITY_KIND_LIBRARY_FINISHED_ACTION: true,
  SETTING_IDENTITY_KIND_INTERMISSION_SUSPEND: true,
  SETTING_IDENTITY_KIND_INTERMISSION_POWER_OFF: true,
  SETTING_IDENTITY_KIND_INTERMISSION_SHARE: true,
  SETTING_IDENTITY_KIND_INTERMISSION_FILL_COLOR: true,
  SETTING_IDENTITY_KIND_ENABLE_THIRD_PARTY_LOG: true,
  SETTING_IDENTITY_KIND_SETTINGS_RETENTION: true,
  SETTING_IDENTITY_KIND_DB_BACKUP_RETENTION: true,
  SETTING_IDENTITY_KIND_LOG_LEVEL: true,
  SETTING_IDENTITY_KIND_IMPORT_SYNC_METADATA: true,
  SETTING_IDENTITY_KIND_METADATA_KINDS: true,
  SETTING_IDENTITY_KIND_ALLOWED_KINDS: true,
  SETTING_IDENTITY_KIND_FORCE_FULL_IMPORT: true,
  SETTING_IDENTITY_KIND_OTLP_ENDPOINT: true,
  SETTING_IDENTITY_KIND_PYROSCOPE_ENDPOINT: true,
  SETTING_IDENTITY_KIND_ENABLE_KERN_LOG: true,
  SETTING_IDENTITY_KIND_ENABLE_DBUS_LOG: true,
  SETTING_IDENTITY_KIND_DICTIONARY_INFO: true,
  SETTING_IDENTITY_KIND_REFRESH_RATE: true,
  SETTING_IDENTITY_KIND_REFRESH_RATE_REGULAR: true,
  SETTING_IDENTITY_KIND_REFRESH_RATE_INVERTED: true,
  SETTING_IDENTITY_KIND_REFRESH_RATE_BY_KIND: true,
  SETTING_IDENTITY_KIND_REFRESH_RATE_BY_KIND_REGULAR: true,
  SETTING_IDENTITY_KIND_REFRESH_RATE_BY_KIND_INVERTED: true,
  SETTING_IDENTITY_KIND_DITHERED_KINDS: true,
  SETTING_IDENTITY_KIND_STARTUP_MODE: true,
  SETTING_IDENTITY_KIND_AUTOSLEEP_MODE: true,
  SETTING_IDENTITY_KIND_INDICATE_AUTOSLEEP_LED: true,
  SETTING_IDENTITY_KIND_AUTOSLEEP_GRACE: true,
};

function hiddenSetting(id: string): boolean {
  return HIDDEN_SETTING_IDS.has(id);
}

function parseOptions(value: unknown): SettingChoice["options"] {
  if (!Array.isArray(value)) return [];
  return value.flatMap((item) => {
    if (!isRecord(item)) return [];
    if (typeof item.id !== "string" || typeof item.label !== "string") {
      return [];
    }
    return [{ id: item.id, label: item.label }];
  });
}

function parseChoiceValue(value: unknown): SettingChoice {
  if (!isRecord(value)) {
    return { selected: "", options: [] };
  }
  return {
    selected: typeof value.selected === "string" ? value.selected : "",
    options: parseOptions(value.options),
  };
}

function parseCheckItems(value: unknown): CheckItem[] {
  if (!Array.isArray(value)) return [];
  return value.flatMap((item) => {
    if (!isRecord(item)) return [];
    if (typeof item.id !== "string" || typeof item.label !== "string") {
      return [];
    }
    return [{ id: item.id, label: item.label, on: item.on === true }];
  });
}

function parsePathString(value: unknown): string | null {
  if (typeof value === "string") return value;
  if (isRecord(value) && typeof value.path === "string") return value.path;
  return null;
}

function parseLibrary(value: unknown): LibraryValue | null {
  if (!isRecord(value)) return null;
  const path = parsePathString(value.path);
  if (path === null) return null;
  return {
    name: typeof value.name === "string" ? value.name : "",
    path: { path },
    finished: parseChoiceValue(value.finished),
  };
}

function parseSettingId(value: unknown): {
  id: string;
  protoId: ProtoSettingId;
} | null {
  const expected =
    'a SettingId message {"kind": "SETTING_IDENTITY_KIND_...", "index"?, "key"?}';
  if (!isRecord(value) || typeof value.kind !== "string") {
    throw new Error(
      `Companion settings row id is ${JSON.stringify(value)}; expected ${expected}`,
    );
  }
  const suffix = value.kind.slice(SETTING_KIND_PREFIX.length);
  if (
    !value.kind.startsWith(SETTING_KIND_PREFIX) ||
    !/^[A-Z][A-Z0-9_]*$/.test(suffix)
  ) {
    throw new Error(
      `Companion settings row id kind ${JSON.stringify(value.kind)} is not a SettingIdentityKind name; expected ${expected}`,
    );
  }
  const protoId: ProtoSettingId = { kind: value.kind };
  if (value.index !== undefined) {
    if (typeof value.index !== "number" || !Number.isInteger(value.index)) {
      throw new Error(
        `Companion settings row id is ${JSON.stringify(value)}; expected ${expected}`,
      );
    }
    protoId.index = value.index;
  }
  if (value.key !== undefined) {
    if (typeof value.key !== "string") {
      throw new Error(
        `Companion settings row id is ${JSON.stringify(value)}; expected ${expected}`,
      );
    }
    protoId.key = value.key;
  }
  if (!KNOWN_SETTING_KINDS[value.kind]) {
    console.warn(
      `Companion settings row kind ${value.kind} is not known to the frontend; skipping it. Add it to KNOWN_SETTING_KINDS in lib/companion.ts to render it.`,
    );
    return null;
  }
  const parts = [
    suffix
      .split("_")
      .map((part) => part.charAt(0).toUpperCase() + part.slice(1).toLowerCase())
      .join(""),
  ];
  if (protoId.index !== undefined) parts.push(String(protoId.index));
  if (protoId.key !== undefined) parts.push(protoId.key);
  return { id: parts.join(":"), protoId };
}

function parseCategoryId(value: unknown): string {
  if (
    typeof value !== "string" ||
    !value.startsWith(CATEGORY_ID_PREFIX) ||
    !/^[A-Z][A-Z0-9_]*$/.test(value.slice(CATEGORY_ID_PREFIX.length))
  ) {
    throw new Error(
      `Companion settings category id is ${JSON.stringify(value)}; expected a CategoryId name like "CATEGORY_ID_LIBRARIES"`,
    );
  }
  return value.slice(CATEGORY_ID_PREFIX.length).toLowerCase();
}

function parseSetting(value: unknown): Setting | null {
  if (!isRecord(value)) {
    throw new Error(
      `Companion settings row is ${JSON.stringify(value)}; expected a Setting message {"id", "label", "value"}`,
    );
  }
  const parsedId = parseSettingId(value.id);
  if (!parsedId) return null;
  if (hiddenSetting(parsedId.id)) return null;

  const base = {
    id: parsedId.id,
    protoId: parsedId.protoId,
    label: typeof value.label === "string" ? value.label : "",
  };
  const payload = isRecord(value.value) ? value.value : value;

  if (typeof payload.toggle === "boolean") {
    return { ...base, kind: "toggle", toggle: payload.toggle };
  }

  if (isRecord(payload.choice)) {
    return {
      ...base,
      kind: "choice",
      choice: parseChoiceValue(payload.choice),
    };
  }

  const refresh = payload.refreshRate ?? payload.refresh_rate;
  if (refresh !== undefined) {
    const parsed = parseRefreshRate(refresh);
    if (!parsed) return null;
    return { ...base, kind: "refreshRate", refreshRate: parsed };
  }

  if (payload.checks !== undefined) {
    const checks = payload.checks;
    const items = isRecord(checks)
      ? parseCheckItems(checks.items)
      : parseCheckItems(checks);
    return { ...base, kind: "checks", items };
  }

  if (payload.library !== undefined) {
    const library = parseLibrary(payload.library);
    if (!library) return null;
    return { ...base, kind: "library", library };
  }

  if (payload.path !== undefined) {
    const path = parsePathString(payload.path);
    if (path === null) return null;
    return { ...base, kind: "path", path };
  }

  if (isRecord(payload.text)) {
    return {
      ...base,
      kind: "text",
      mode: parseTextMode(payload.text.mode),
      text: typeof payload.text.text === "string" ? payload.text.text : "",
    };
  }

  if (typeof payload.text === "string") {
    return { ...base, kind: "text", mode: "text", text: payload.text };
  }

  console.warn(
    `Companion settings row ${base.id} has no recognized value; expected one of toggle, text, choice, refreshRate, checks, path, library`,
  );
  return null;
}

function parseSettings(value: unknown): Category[] {
  if (!isRecord(value)) {
    throw new Error("Companion settings response is invalid");
  }
  if (value.categories === undefined) return [];
  if (!Array.isArray(value.categories)) {
    throw new Error("Companion settings response is invalid");
  }

  return value.categories.flatMap((category) => {
    if (!isRecord(category)) {
      throw new Error(
        `Companion settings category is ${JSON.stringify(category)}; expected a SettingsCategory message {"id", "label", "settings"}`,
      );
    }
    const settings = Array.isArray(category.settings)
      ? category.settings.flatMap((setting) => {
          const parsed = parseSetting(setting);
          return parsed ? [parsed] : [];
        })
      : [];
    return [
      {
        id: parseCategoryId(category.id),
        label: typeof category.label === "string" ? category.label : "",
        settings,
      },
    ];
  });
}

function parseTextMode(value: unknown): TextMode {
  if (value === 2 || value === "TEXT_MODE_INTEGER") return "integer";
  if (value === 3 || value === "TEXT_MODE_NUMBER") return "number";
  if (value === 4 || value === "TEXT_MODE_HOSTNAME") return "hostname";
  if (value === 5 || value === "TEXT_MODE_COORDINATES") return "coordinates";
  return "text";
}

function parseRate(value: unknown): number | null {
  if (value === undefined) return 0;
  if (
    typeof value === "number" &&
    Number.isInteger(value) &&
    value >= 0 &&
    value <= 255
  ) {
    return value;
  }
  return null;
}

function parseRefreshRate(value: unknown): RefreshRateValue | null {
  if (!isRecord(value)) return null;
  const regular = parseRate(value.regular);
  const inverted = parseRate(value.inverted);
  if (regular === null || inverted === null) return null;
  const byKindRaw = value.byKind ?? value.by_kind;
  const byKind = Array.isArray(byKindRaw)
    ? byKindRaw.flatMap((item) => {
        if (!isRecord(item) || typeof item.extension !== "string") return [];
        const itemRegular = parseRate(item.regular);
        const itemInverted = parseRate(item.inverted);
        if (itemRegular === null || itemInverted === null) return [];
        return [
          {
            extension: item.extension,
            regular: itemRegular,
            inverted: itemInverted,
          },
        ];
      })
    : [];
  const available = Array.isArray(value.available)
    ? value.available.flatMap((item) =>
        typeof item === "string" ? [item] : [],
      )
    : [];
  return { regular, inverted, byKind, available };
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

function isRefreshRate(value: SettingInput): value is RefreshRateValue {
  return (
    typeof value === "object" &&
    "regular" in value &&
    "inverted" in value &&
    "byKind" in value
  );
}

function isChecksValue(value: SettingInput): value is ChecksValue {
  return typeof value === "object" && "items" in value;
}

function isPathValue(value: SettingInput): value is PathValue {
  return (
    typeof value === "object" &&
    "path" in value &&
    typeof value.path === "string"
  );
}

function isLibraryValue(value: SettingInput): value is LibraryValue {
  return (
    typeof value === "object" &&
    "name" in value &&
    "path" in value &&
    typeof value.path === "object" &&
    "finished" in value
  );
}

export function isLibraryRemove(value: SettingInput): boolean {
  return isLibraryValue(value) && value.remove === true;
}

const FILL_COLOR_WHITE = "#ffffff";
const FILL_COLOR_BLACK = "#000000";

export function fillColorChoice(
  choice: SettingChoice,
  selected = choice.selected,
): SettingChoice {
  const options = choice.options.filter(
    (option) =>
      option.id === FILL_COLOR_WHITE || option.id === FILL_COLOR_BLACK,
  );
  if (
    selected !== FILL_COLOR_WHITE &&
    selected !== FILL_COLOR_BLACK &&
    selected !== ""
  ) {
    options.push({ id: selected, label: selected });
  }
  return { selected, options };
}

export function withSettingValue(
  setting: Setting,
  value: SettingInput,
): Setting {
  if (setting.kind === "toggle" && typeof value === "boolean") {
    return { ...setting, toggle: value };
  }
  if (setting.kind === "choice" && typeof value === "string") {
    if (setting.id === "IntermissionFillColor") {
      return { ...setting, choice: fillColorChoice(setting.choice, value) };
    }
    const options = setting.choice.options.some((option) => option.id === value)
      ? setting.choice.options
      : [...setting.choice.options, { id: value, label: value }];
    return { ...setting, choice: { selected: value, options } };
  }
  if (setting.kind === "text" && typeof value === "string") {
    return { ...setting, text: value };
  }
  if (setting.kind === "refreshRate" && isRefreshRate(value)) {
    return { ...setting, refreshRate: value };
  }
  if (setting.kind === "checks" && isChecksValue(value)) {
    return { ...setting, items: value.items };
  }
  if (setting.kind === "path" && isPathValue(value)) {
    return { ...setting, path: value.path };
  }
  if (setting.kind === "library" && isLibraryValue(value)) {
    return {
      ...setting,
      label: value.name || setting.label,
      protoId: { ...setting.protoId, key: value.path.path },
      library: value,
    };
  }
  return setting;
}

export function applySetting(
  categories: Category[],
  id: string,
  value: SettingInput,
): Category[] {
  if (isLibraryRemove(value)) {
    return categories.map((category) => ({
      ...category,
      settings: category.settings.filter((setting) => setting.id !== id),
    }));
  }
  return categories.map((category) => ({
    ...category,
    settings: category.settings.map((setting) =>
      setting.id === id ? withSettingValue(setting, value) : setting,
    ),
  }));
}

export function takeQueuedUpdate(
  queue: Map<string, SettingInput>,
  categories: Category[] | null,
): [string, SettingInput] | undefined {
  const known = new Set(
    (categories ?? []).flatMap((category) =>
      category.settings.map((setting) => setting.id),
    ),
  );
  for (const [id, value] of queue) {
    queue.delete(id);
    if (known.has(id)) return [id, value];
  }
  return undefined;
}

function updateBody(setting: Setting, value: SettingInput) {
  if (setting.kind === "toggle" && typeof value === "boolean") {
    return { id: setting.protoId, value: { toggle: value } };
  }
  if (setting.kind === "choice" && typeof value === "string") {
    return { id: setting.protoId, value: { choice: { selected: value } } };
  }
  if (setting.kind === "text" && typeof value === "string") {
    return {
      id: setting.protoId,
      value: {
        text: { text: value, mode: TEXT_MODE_NAMES[setting.mode] },
      },
    };
  }
  if (setting.kind === "refreshRate" && isRefreshRate(value)) {
    return {
      id: setting.protoId,
      value: {
        refreshRate: {
          regular: value.regular,
          inverted: value.inverted,
          byKind: value.byKind.map((entry) => ({
            extension: entry.extension,
            regular: entry.regular,
            inverted: entry.inverted,
          })),
        },
      },
    };
  }
  if (setting.kind === "checks" && isChecksValue(value)) {
    return {
      id: setting.protoId,
      value: { checks: { items: value.items } },
    };
  }
  if (setting.kind === "path" && isPathValue(value)) {
    return { id: setting.protoId, value: { path: { path: value.path } } };
  }
  if (setting.kind === "library" && isLibraryValue(value)) {
    return {
      id: setting.protoId,
      value: {
        library: {
          name: value.name,
          path: { path: value.path.path },
          finished: { selected: value.finished.selected },
        },
      },
    };
  }
  throw new Error("Companion setting value does not match its kind");
}

const TEXT_MODE_NAMES: Record<TextMode, string> = {
  text: "TEXT_MODE_TEXT",
  integer: "TEXT_MODE_INTEGER",
  number: "TEXT_MODE_NUMBER",
  hostname: "TEXT_MODE_HOSTNAME",
  coordinates: "TEXT_MODE_COORDINATES",
};

function libraryBody(value: LibraryValue) {
  return {
    library: {
      name: value.name,
      path: { path: value.path.path },
      finished: { selected: value.finished.selected },
    },
  };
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
let gateWaiters: Array<() => void> = [];
const rejectionListeners = new Set<(pin: string) => void>();

type PinCheck = { pin: string; session: number; outcome: Promise<void> };
let lastPinCheck: PinCheck | null = null;

function wakeGateWaiters() {
  const waiters = gateWaiters;
  gateWaiters = [];
  for (const wake of waiters) wake();
}

function resetPinGate() {
  gateSession += 1;
  confirmedPin = null;
  rejectedPins = new Set();
  gateWaiters = [];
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
  wakeGateWaiters();
  for (const listener of rejectionListeners) listener(pin);
}

/** Lets a PIN the user typed again be presented even though it was rejected before. */
export function allowPin(pin: string): void {
  rejectedPins.delete(pin);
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

async function admitPin(pin: string, probe: boolean): Promise<void> {
  for (;;) {
    if (gateUsers === 0) return;
    if (rejectedPins.has(pin)) throw localUnauthorized();
    if (probe || confirmedPin === pin) return;
    const { promise, resolve } = Promise.withResolvers<void>();
    gateWaiters.push(resolve);
    await promise;
  }
}

async function withPin<T>(
  pin: string,
  probe: boolean,
  send: () => Promise<T>,
): Promise<T> {
  await admitPin(pin, probe);
  try {
    return await send();
  } catch (error) {
    if (isUnauthorized(error)) markPinRejected(pin);
    throw error;
  }
}

async function postJson(
  token: string,
  url: string,
  body: unknown,
  probe = false,
): Promise<unknown> {
  return withPin(token, probe, async () => {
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
  });
}

export function isUnauthorized(error: unknown): boolean {
  return (
    typeof error === "object" &&
    error !== null &&
    "status" in error &&
    (error as { status: unknown }).status === 401
  );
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

/** Removing a library renumbers the server's rows, so the view must reload. */
export function shouldReloadAfterLibraryChange(
  change: "remove" | "update",
): boolean {
  return change === "remove";
}

export async function listSettings(token: string): Promise<Category[]> {
  return parseSettings(await postJson(token, listUrl, {}));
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

export async function addLibrary(
  token: string,
  value: LibraryValue,
): Promise<void> {
  await postJson(token, addLibraryUrl, libraryBody(value));
}

export async function removeLibrary(
  token: string,
  setting: Setting,
): Promise<void> {
  await postJson(token, removeLibraryUrl, { id: setting.protoId });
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

function parseCompanionEvent(message: unknown): CompanionEvent {
  const event = expectRecord(message, "watch event");
  if ("status" in event) {
    const status = expectRecord(event.status, "status");
    return {
      kind: "status",
      status: {
        version: versionText(status),
        hostname: statusText(status, "hostname"),
        locale: localeText(status),
      },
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

/**
 * Checks `token` against the device. One check per PIN and device session: a call
 * while one is pending, or after it settled in the same session, shares its outcome.
 */
export function checkPin(token: string): Promise<void> {
  const session = gateSession;
  if (lastPinCheck?.pin === token && lastPinCheck.session === session) {
    return lastPinCheck.outcome;
  }
  const outcome = postJson(token, checkPinUrl, {}, true).then(() => undefined);
  lastPinCheck = { pin: token, session, outcome };
  return outcome;
}

export async function updateSetting(
  token: string,
  setting: Setting,
  value: SettingInput,
): Promise<void> {
  await postJson(token, updateUrl, updateBody(setting, value));
}

export type LogKind = "run" | "launcher";
export type LogLevel = "trace" | "debug" | "info" | "warn" | "error";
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
  levels: LogLevel[];
  targets: string[];
  text: string;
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
  levels: { level: LogLevel; lines: number }[];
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

const LOG_LEVEL_NAMES: Record<LogLevel, string> = {
  trace: "LOG_LEVEL_TRACE",
  debug: "LOG_LEVEL_DEBUG",
  info: "LOG_LEVEL_INFO",
  warn: "LOG_LEVEL_WARN",
  error: "LOG_LEVEL_ERROR",
};

const LOG_LEVELS: Record<string, LogLevel> = {
  LOG_LEVEL_TRACE: "trace",
  LOG_LEVEL_DEBUG: "debug",
  LOG_LEVEL_INFO: "info",
  LOG_LEVEL_WARN: "warn",
  LOG_LEVEL_ERROR: "error",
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
      const name = enumField(level, "level", LOG_LEVELS);
      if (name === null) {
        throw new Error("Companion logs response level count has no level");
      }
      return { level: name, lines: uint64Field(level, "lines") };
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
  return withPin(token, false, send);
}

export async function listLogs(token: string): Promise<LogFile[]> {
  const body = expectRecord(await postJson(token, logsListUrl, {}), "list");
  return listField(body, "logs").map(parseLogFile);
}

export async function readLogPage(
  token: string,
  request: LogReadRequest,
): Promise<LogPage> {
  return parseLogPage(
    await postJson(token, logsReadUrl, {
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
      },
    }),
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
): Promise<OtaBuildStatus> {
  return parseOtaBuildStatus(
    await postJson(token, otaGetBuildStatusUrl, { number, headSha }),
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
