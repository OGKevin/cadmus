import { createHash } from "node:crypto";

/**
 * @param {string} code
 * @returns {string}
 */
export function normalizeMermaid(code) {
  return code.replace(/\r\n?/g, "\n").trim();
}

/**
 * @param {string} code
 * @returns {string}
 */
export function diagramId(code) {
  return createHash("sha256").update(normalizeMermaid(code)).digest("hex");
}
