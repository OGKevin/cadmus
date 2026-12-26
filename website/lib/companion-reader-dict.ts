import {
  companionErrorCode,
  dictBool,
  dictEnum,
  dictList,
  dictMessage,
  dictRecord,
  dictString,
  isUnauthorized,
  postJson,
  type DictionaryKind,
  type DictionarySource,
} from "./companion.ts";

/**
 * The reader.dict page of a dictionary in the page locale. `website` is the
 * English page; other addresses are returned unchanged.
 */
export function dictionaryPageUrl(
  entry: { source: DictionarySource; website: string },
  locale: string,
): string {
  const { source, website } = entry;
  const fromReaderDict =
    source === "readerDictMonolingual" || source === "readerDictPaid";
  if (locale === "en" || !fromReaderDict || !URL.canParse(website)) {
    return website;
  }
  const url = new URL(website);
  url.pathname = `/${locale}${url.pathname}`;
  return url.toString();
}

export const READER_DICT_SUPPORT_URL =
  "https://www.reader-dict.com/support/index.php";

export type PurchaseStatus =
  "active" | "needsRestore" | "revoked" | "unspecified";

export type PurchasedDictionary = {
  id: string;
  status: PurchaseStatus;
  order: string;
  fromLanguage: string;
  toLanguage: string;
  kind: DictionaryKind;
};

export type PendingPurchase = {
  id: string;
  code: string;
  url: string;
  expires: string;
  fromLanguage: string;
  toLanguage: string;
  kind: DictionaryKind;
};

export type PendingRestore = {
  code: string;
  expires: string;
};

export type Purchases = {
  dictionaries: PurchasedDictionary[];
  pending: PendingPurchase[];
  restore: PendingRestore | null;
  licenseRejected: boolean;
};

export type CompanionPurchasesApi = {
  getPurchases(token: string): Promise<Purchases>;
  startPurchase(token: string, id: string, locale: string): Promise<Purchases>;
  startRestore(token: string): Promise<Purchases>;
  removePurchase(token: string, id: string): Promise<Purchases>;
};

const PURCHASE_STATUSES: Record<string, PurchaseStatus> = {
  READER_DICT_PURCHASE_STATUS_ACTIVE: "active",
  READER_DICT_PURCHASE_STATUS_NEEDS_RESTORE: "needsRestore",
  READER_DICT_PURCHASE_STATUS_REVOKED: "revoked",
};

const DICTIONARY_KINDS: Record<string, DictionaryKind> = {
  DICTIONARY_KIND_MONOLINGUAL: "monolingual",
  DICTIONARY_KIND_BILINGUAL: "bilingual",
  DICTIONARY_KIND_UNIVERSAL: "universal",
};

function parsePurchasedDictionary(value: unknown): PurchasedDictionary {
  const record = dictRecord(value, "purchased dictionary");
  const path = "purchased dictionary";
  return {
    id: dictString(record, "id", path),
    status: dictEnum(record, "status", path, PURCHASE_STATUSES),
    order: dictString(record, "order", path),
    fromLanguage: dictString(record, "fromLanguage", path),
    toLanguage: dictString(record, "toLanguage", path),
    kind: dictEnum(record, "kind", path, DICTIONARY_KINDS),
  };
}

function parsePendingPurchase(value: unknown): PendingPurchase {
  const record = dictRecord(value, "pending purchase");
  const path = "pending purchase";
  return {
    id: dictString(record, "id", path),
    code: dictString(record, "code", path),
    url: dictString(record, "url", path),
    expires: dictString(record, "expires", path),
    fromLanguage: dictString(record, "fromLanguage", path),
    toLanguage: dictString(record, "toLanguage", path),
    kind: dictEnum(record, "kind", path, DICTIONARY_KINDS),
  };
}

function parsePendingRestore(record: Record<string, unknown>): PendingRestore {
  const path = "pending restore";
  return {
    code: dictString(record, "code", path),
    expires: dictString(record, "expires", path),
  };
}

export function parsePurchases(value: unknown): Purchases {
  const record = dictRecord(value, "purchases");
  const path = "purchases";
  const restore = dictMessage(record, "restore", path);
  return {
    dictionaries: dictList(
      record,
      "dictionaries",
      path,
      parsePurchasedDictionary,
    ),
    pending: dictList(record, "pending", path, parsePendingPurchase),
    restore: restore ? parsePendingRestore(restore) : null,
    licenseRejected: dictBool(record, "licenseRejected", path),
  };
}

const purchasesUrl = (method: string) =>
  `/cadmus.api.public.v1.ReaderDict/${method}`;

export const livePurchasesApi: CompanionPurchasesApi = {
  async getPurchases(token) {
    return parsePurchases(
      await postJson(token, purchasesUrl("GetPurchases"), {}),
    );
  },
  async startPurchase(token, id, locale) {
    return parsePurchases(
      await postJson(token, purchasesUrl("StartPurchase"), { id, locale }),
    );
  },
  async startRestore(token) {
    return parsePurchases(
      await postJson(token, purchasesUrl("StartRestore"), {}),
    );
  },
  async removePurchase(token, id) {
    return parsePurchases(
      await postJson(token, purchasesUrl("RemovePurchase"), { id }),
    );
  },
};

export type PurchaseFailure =
  | "unauthorized"
  | "noKey"
  | "unreachable"
  | "connection"
  | "service"
  | "tooMany"
  | "rejected"
  | "other";

function isConnectionFailure(error: unknown): boolean {
  return (
    error instanceof TypeError ||
    (error instanceof Error && error.name === "AbortError")
  );
}

/** Maps a failed Purchase, Restore or RemovePurchase request to what the page can offer. */
export function classifyPurchaseFailure(error: unknown): PurchaseFailure {
  const code = companionErrorCode(error);
  if (isUnauthorized(error) || code === "unauthenticated") {
    return "unauthorized";
  }
  if (code === "failed_precondition") return "noKey";
  if (code === "internal") return "service";
  if (code === "unavailable") return "unreachable";
  if (code === "resource_exhausted") return "tooMany";
  if (code === "permission_denied") return "rejected";
  if (isConnectionFailure(error)) return "connection";
  return "other";
}

function isPrivateIPv4(host: string): boolean {
  const parts = host.split(".");
  if (parts.length !== 4) return false;
  const numbers = parts.map(Number);
  if (
    numbers.some((part) => !Number.isInteger(part) || part < 0 || part > 255)
  ) {
    return false;
  }
  const [first, second] = numbers;
  if (first === undefined || second === undefined) return false;
  return (
    first === 10 ||
    (first === 192 && second === 168) ||
    (first === 172 && second >= 16 && second <= 31)
  );
}

function isDevelopmentHost(hostname: string): boolean {
  const host = hostname.toLowerCase();
  return (
    host === "localhost" ||
    host === "[::1]" ||
    host === "::1" ||
    host.endsWith(".localhost") ||
    host.endsWith(".local") ||
    host.endsWith(".test") ||
    host.startsWith("127.") ||
    isPrivateIPv4(host)
  );
}

/** Only https:, or http: for a development address; anything else is null. */
export function paymentLink(url: string): string | null {
  let parsed: URL;
  try {
    parsed = new URL(url);
  } catch {
    return null;
  }
  if (!parsed.hostname) return null;
  if (parsed.protocol === "https:") return url;
  if (parsed.protocol === "http:" && isDevelopmentHost(parsed.hostname)) {
    return url;
  }
  return null;
}
