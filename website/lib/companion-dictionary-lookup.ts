import {
  dictBool,
  dictEnum,
  dictList,
  dictRecord,
  dictString,
  postJson,
} from "./companion.ts";

export type LookupProblem = "unspecified" | "indexing" | "unreadable";

export type DictionaryEntry = {
  headword: string;
  body: string;
};

export type DictionaryMatches = {
  dictionary: string;
  entries: DictionaryEntry[];
  problem: LookupProblem;
  truncated: boolean;
};

export type LookUpResponse = {
  dictionaries: DictionaryMatches[];
  similar: string[];
};

export type SuggestResponse = {
  words: string[];
};

const LOOKUP_PROBLEMS: Record<string, LookupProblem> = {
  LOOKUP_PROBLEM_INDEXING: "indexing",
  LOOKUP_PROBLEM_UNREADABLE: "unreadable",
};

const lookupUrl = (method: string) =>
  `/cadmus.api.public.v1.DictionaryLookup/${method}`;

function dictStringItem(value: unknown, path: string): string {
  if (typeof value !== "string") {
    throw new Error(
      `Companion dictionaries response ${path} is ${JSON.stringify(value)}; expected a string`,
    );
  }
  return value;
}

export function parseDictionaryEntry(value: unknown): DictionaryEntry {
  const record = dictRecord(value, "dictionary entry");
  const path = "dictionary entry";
  return {
    headword: dictString(record, "headword", path),
    body: dictString(record, "body", path),
  };
}

export function parseDictionaryMatches(value: unknown): DictionaryMatches {
  const record = dictRecord(value, "dictionary matches");
  const path = "dictionary matches";
  return {
    dictionary: dictString(record, "dictionary", path),
    entries: dictList(record, "entries", path, parseDictionaryEntry),
    problem: dictEnum(record, "problem", path, LOOKUP_PROBLEMS),
    truncated: dictBool(record, "truncated", path),
  };
}

export function parseLookUpResponse(value: unknown): LookUpResponse {
  const record = dictRecord(value, "lookup response");
  const path = "lookup response";
  return {
    dictionaries: dictList(
      record,
      "dictionaries",
      path,
      parseDictionaryMatches,
    ),
    similar: dictList(record, "similar", path, (item) =>
      dictStringItem(item, "lookup response.similar"),
    ),
  };
}

export function parseSuggestResponse(value: unknown): SuggestResponse {
  const record = dictRecord(value, "suggest response");
  const path = "suggest response";
  return {
    words: dictList(record, "words", path, (item) =>
      dictStringItem(item, "suggest response.words"),
    ),
  };
}

export async function lookUp(
  token: string,
  word: string,
  dictionary = "",
  signal?: AbortSignal,
): Promise<LookUpResponse> {
  const body = dictionary ? { word, dictionary } : { word };
  return parseLookUpResponse(
    await postJson(token, lookupUrl("LookUp"), body, false, signal),
  );
}

export async function suggest(
  token: string,
  prefix: string,
  dictionary = "",
  signal?: AbortSignal,
): Promise<string[]> {
  const body = dictionary ? { prefix, dictionary } : { prefix };
  return parseSuggestResponse(
    await postJson(token, lookupUrl("Suggest"), body, false, signal),
  ).words;
}
