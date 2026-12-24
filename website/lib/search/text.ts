const CALLOUT_MARKER = /\[!(?:NOTE|TIP|IMPORTANT|WARNING|CAUTION)\]/gi;

export function cleanSearchText(value: string): string {
  return value
    .replace(CALLOUT_MARKER, "")
    .replace(/<[^>]*>/g, " ")
    .replace(/\[([^\]]+)\]\([^)]+\)/g, "$1")
    .replace(/\\([*_`\[\]])/g, "$1")
    .replace(/[`*_~]/g, "")
    .replace(/[ \t]+/g, " ")
    .replace(/\s*\n\s*/g, " ")
    .replace(/\s+([.,:;!?)\]])/g, "$1")
    .trim();
}

export function searchableText(value: string): string {
  return cleanSearchText(value)
    .toLowerCase()
    .normalize("NFKD")
    .replace(/[\u0300-\u036f]/g, "");
}
