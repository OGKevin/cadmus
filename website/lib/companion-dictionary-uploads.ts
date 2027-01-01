import {
  dictEnum,
  dictRecord,
  dictString,
  dictUint64,
  postJson,
} from "./companion.ts";
import { languageName } from "./companion-dictionaries.ts";

export type UploadFileInfo = {
  name: string;
  sizeBytes: number;
};

export type UploadIssue =
  | { kind: "unsupported"; names: string[] }
  | { kind: "zipWithOthers" }
  | { kind: "zipCount" }
  | { kind: "missingIndex" }
  | { kind: "missingDictionary" }
  | { kind: "dictionaryCount" }
  | { kind: "indexCount" }
  | { kind: "indexMismatch"; expected: string };

export type UploadPart = {
  offset: number;
  length: number;
};

function lowerName(file: UploadFileInfo): string {
  return file.name.toLowerCase();
}

function isKnownUploadFile(file: UploadFileInfo): boolean {
  const name = lowerName(file);
  return (
    name.endsWith(".zip") ||
    name.endsWith(".dict") ||
    name.endsWith(".dict.dz") ||
    name.endsWith(".index")
  );
}

function isDictionaryFile(file: UploadFileInfo): boolean {
  const name = lowerName(file);
  return name.endsWith(".dict") || name.endsWith(".dict.dz");
}

function dictionaryStem(name: string): string {
  const lower = name.toLowerCase();
  if (lower.endsWith(".dict.dz")) {
    return name.slice(0, -".dict.dz".length);
  }
  if (lower.endsWith(".dict")) {
    return name.slice(0, -".dict".length);
  }
  return name;
}

export function validateUploadFiles(
  files: readonly UploadFileInfo[],
): UploadIssue[] {
  if (files.length === 0) {
    return [];
  }

  const issues: UploadIssue[] = [];
  const unsupported = files.filter((file) => !isKnownUploadFile(file));
  const zips = files.filter((file) => lowerName(file).endsWith(".zip"));
  const dictionaries = files.filter(isDictionaryFile);
  const indexes = files.filter((file) => lowerName(file).endsWith(".index"));

  if (unsupported.length > 0) {
    issues.push({
      kind: "unsupported",
      names: unsupported.map((file) => file.name),
    });
  }

  if (zips.length > 0 && files.length > 1) {
    issues.push({ kind: "zipWithOthers" });
  }

  if (zips.length > 1) {
    issues.push({ kind: "zipCount" });
  }

  if (dictionaries.length > 0 && indexes.length === 0) {
    issues.push({ kind: "missingIndex" });
  }

  if (dictionaries.length === 0 && indexes.length > 0) {
    issues.push({ kind: "missingDictionary" });
  }

  if (dictionaries.length > 1) {
    issues.push({ kind: "dictionaryCount" });
  }

  if (indexes.length > 1) {
    issues.push({ kind: "indexCount" });
  }

  if (dictionaries.length === 1 && indexes.length === 1) {
    const dictStem = dictionaryStem(dictionaries[0].name);
    const indexStem = indexes[0].name.slice(0, -".index".length);
    if (dictStem.toLowerCase() !== indexStem.toLowerCase()) {
      issues.push({
        kind: "indexMismatch",
        expected: `${dictStem}.index`,
      });
    }
  }

  return issues;
}

export function totalUploadBytes(files: readonly UploadFileInfo[]): number {
  return files.reduce((total, file) => total + file.sizeBytes, 0);
}

export function deriveUploadName(files: readonly UploadFileInfo[]): string {
  const first = files.find((file) => isKnownUploadFile(file));
  if (!first) {
    return "";
  }
  const name = first.name;
  const lower = name.toLowerCase();
  let stem = name;
  if (lower.endsWith(".dict.dz")) {
    stem = name.slice(0, -".dict.dz".length);
  } else if (lower.endsWith(".dict")) {
    stem = name.slice(0, -".dict".length);
  } else if (lower.endsWith(".index")) {
    stem = name.slice(0, -".index".length);
  } else if (lower.endsWith(".zip")) {
    stem = name.slice(0, -".zip".length);
  }
  const cleaned = stem.replace(/[-_]+/g, " ").trim();
  if (!cleaned) {
    return "";
  }
  return cleaned.charAt(0).toUpperCase() + cleaned.slice(1);
}

export function uploadParts(
  sizeBytes: number,
  maxPartBytes: number,
): UploadPart[] {
  if (!Number.isSafeInteger(sizeBytes) || sizeBytes < 0) {
    throw new RangeError("Upload size must be a non-negative integer");
  }
  if (!Number.isSafeInteger(maxPartBytes) || maxPartBytes <= 0) {
    throw new RangeError("Part size must be a positive integer");
  }
  const parts: UploadPart[] = [];
  for (let offset = 0; offset < sizeBytes; offset += maxPartBytes) {
    parts.push({
      offset,
      length: Math.min(maxPartBytes, sizeBytes - offset),
    });
  }
  return parts;
}

export function encodeBase64(bytes: Uint8Array): string {
  const chunkSize = 0x8000;
  let binary = "";
  for (let index = 0; index < bytes.length; index += chunkSize) {
    binary += String.fromCharCode(...bytes.subarray(index, index + chunkSize));
  }
  return btoa(binary);
}

export type StartUploadInput = {
  name: string;
  language: string;
  files: UploadFileInfo[];
};

export function startUploadBody(
  input: StartUploadInput,
): Record<string, unknown> {
  const body: Record<string, unknown> = {};
  if (input.name) body.name = input.name;
  if (input.language) body.language = input.language;
  if (input.files.length > 0) {
    body.files = input.files.map((file) => {
      const entry: Record<string, unknown> = {};
      if (file.name) entry.name = file.name;
      if (file.sizeBytes > 0) entry.sizeBytes = String(file.sizeBytes);
      return entry;
    });
  }
  return body;
}

export type SendPartInput = {
  upload: string;
  file: number;
  offset: number;
  data: Uint8Array;
};

export function sendPartBody(input: SendPartInput): Record<string, unknown> {
  const body: Record<string, unknown> = {};
  if (input.upload) body.upload = input.upload;
  if (input.file !== 0) body.file = input.file;
  if (input.offset !== 0) body.offset = String(input.offset);
  if (input.data.length > 0) body.data = encodeBase64(input.data);
  return body;
}

export const UPLOAD_REFUSALS = [
  "unspecified",
  "fileType",
  "fileSet",
  "name",
  "nameTaken",
  "tooLarge",
  "insufficientSpace",
  "unreadable",
  "storage",
] as const;

export type UploadRefusal = (typeof UPLOAD_REFUSALS)[number];

const UPLOAD_REFUSAL_ENUM: Record<string, UploadRefusal> = {
  UPLOAD_REFUSAL_UNSPECIFIED: "unspecified",
  UPLOAD_REFUSAL_FILE_TYPE: "fileType",
  UPLOAD_REFUSAL_FILE_SET: "fileSet",
  UPLOAD_REFUSAL_NAME: "name",
  UPLOAD_REFUSAL_NAME_TAKEN: "nameTaken",
  UPLOAD_REFUSAL_TOO_LARGE: "tooLarge",
  UPLOAD_REFUSAL_INSUFFICIENT_SPACE: "insufficientSpace",
  UPLOAD_REFUSAL_UNREADABLE: "unreadable",
  UPLOAD_REFUSAL_STORAGE: "storage",
};

function parseRefusal(
  record: Record<string, unknown>,
  path: string,
): UploadRefusal | null {
  const raw = record.refusal;
  if (raw === undefined || raw === null) return null;
  return dictEnum(record, "refusal", path, UPLOAD_REFUSAL_ENUM);
}

export type UploadStart = {
  refusal: UploadRefusal | null;
  upload: string;
  maxPartBytes: number;
};

export function parseUploadStart(value: unknown): UploadStart {
  const record = dictRecord(value, "upload start");
  const path = "upload start";
  const maxPartBytes = dictUint64(record, "maxPartBytes", path);
  if (maxPartBytes > 0xffffffff) {
    throw new Error(
      `Companion dictionaries response ${path} field maxPartBytes is ${maxPartBytes}; expected a uint32`,
    );
  }
  return {
    refusal: parseRefusal(record, path),
    upload: dictString(record, "upload", path),
    maxPartBytes,
  };
}

export type UploadFinish = {
  refusal: UploadRefusal | null;
  dictionary: string;
};

export function parseUploadFinish(value: unknown): UploadFinish {
  const record = dictRecord(value, "upload finish");
  const path = "upload finish";
  return {
    refusal: parseRefusal(record, path),
    dictionary: dictString(record, "dictionary", path),
  };
}

const uploadsUrl = (method: string) =>
  `/cadmus.api.public.v1.DictionaryUploads/${method}`;

export async function startDictionaryUpload(
  token: string,
  input: StartUploadInput,
  signal?: AbortSignal,
): Promise<UploadStart> {
  return parseUploadStart(
    await postJson(
      token,
      uploadsUrl("Start"),
      startUploadBody(input),
      false,
      signal,
    ),
  );
}

export async function sendDictionaryUploadPart(
  token: string,
  input: SendPartInput,
  signal?: AbortSignal,
): Promise<void> {
  await postJson(
    token,
    uploadsUrl("SendPart"),
    sendPartBody(input),
    false,
    signal,
  );
}

export async function finishDictionaryUpload(
  token: string,
  upload: string,
  signal?: AbortSignal,
): Promise<UploadFinish> {
  return parseUploadFinish(
    await postJson(token, uploadsUrl("Finish"), { upload }, false, signal),
  );
}

export async function cancelDictionaryUpload(
  token: string,
  upload: string,
  signal?: AbortSignal,
): Promise<void> {
  await postJson(token, uploadsUrl("Cancel"), { upload }, false, signal);
}

const UPLOAD_LANGUAGE_CODES = [
  "af",
  "am",
  "ar",
  "az",
  "be",
  "bg",
  "bn",
  "bs",
  "ca",
  "cs",
  "cy",
  "da",
  "de",
  "el",
  "en",
  "es",
  "et",
  "eu",
  "fa",
  "fi",
  "fr",
  "ga",
  "gl",
  "gu",
  "he",
  "hi",
  "hr",
  "hu",
  "hy",
  "id",
  "is",
  "it",
  "ja",
  "ka",
  "kk",
  "km",
  "kn",
  "ko",
  "la",
  "lo",
  "lt",
  "lv",
  "mk",
  "ml",
  "mn",
  "mr",
  "ms",
  "my",
  "ne",
  "nl",
  "no",
  "pa",
  "pl",
  "pt",
  "ro",
  "ru",
  "si",
  "sk",
  "sl",
  "sq",
  "sr",
  "sv",
  "sw",
  "ta",
  "te",
  "th",
  "tr",
  "uk",
  "ur",
  "uz",
  "vi",
  "zh",
  "zu",
] as const;

export function uploadLanguageOptions(locale: string): string[] {
  return [...UPLOAD_LANGUAGE_CODES].sort((left, right) =>
    languageName(left, locale).localeCompare(
      languageName(right, locale),
      locale,
    ),
  );
}
