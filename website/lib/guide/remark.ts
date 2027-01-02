import type { Root as HastRoot } from "hast";
import type { Root as MdastRoot } from "mdast";
import { remark } from "remark";
import remarkGfm from "remark-gfm";
import {
  diagramId,
  normalizeMermaid,
} from "../../components/guide/media/diagram-id.mjs";
import {
  rewriteAssetSrc,
  rewriteDocHref,
  stripHtmlComments,
  type LinkRewriteOptions,
} from "./markdown.ts";

type TreeLike = {
  type: string;
  value?: string;
  url?: string;
  title?: string | null;
  alt?: string | null;
  tagName?: string;
  properties?: Record<string, unknown>;
  data?: Record<string, unknown>;
  children?: TreeLike[];
};

type ParsedHtmlTag = {
  tag: string;
  attrs: Record<string, string | true>;
  end: number;
  selfClosing: boolean;
};

type AllowedOpening = {
  tag: "details" | "div" | "a";
  attrs: Record<string, string | true>;
  remainder: string;
};

export function createBlocksParser() {
  const parser = remark().use(remarkGfm);
  return (text: string): TreeLike[] =>
    (parser.parse(text).children ?? []) as unknown as TreeLike[];
}

function visitTree(tree: TreeLike, visitor: (node: TreeLike) => void): void {
  if (!tree) return;
  visitor(tree);
  for (const child of tree.children ?? []) {
    if (child) visitTree(child, visitor);
  }
}

function visitChildren(
  node: TreeLike,
  visitor: (child: TreeLike, parent: TreeLike, index: number) => void,
): void {
  const children = node.children ?? [];
  for (let index = 0; index < children.length; index += 1) {
    const child = children[index];
    if (child) {
      visitor(child, node, index);
    }
  }
}

function parseHtmlTag(value: string, start: number): ParsedHtmlTag | null {
  if (value[start] !== "<") {
    return null;
  }
  let index = start + 1;
  if (index >= value.length || value[index] === "/" || value[index] === "!") {
    return null;
  }
  const nameMatch = /^[A-Za-z][A-Za-z0-9-]*/.exec(value.slice(index));
  if (!nameMatch) {
    return null;
  }
  const tag = nameMatch[0].toLowerCase();
  index += nameMatch[0].length;
  const attrs: Record<string, string | true> = {};
  while (index < value.length) {
    while (index < value.length && /\s/.test(value[index] ?? "")) {
      index += 1;
    }
    if (index >= value.length) {
      return null;
    }
    if (value[index] === ">") {
      return { tag, attrs, end: index + 1, selfClosing: false };
    }
    if (value[index] === "/" && value[index + 1] === ">") {
      return { tag, attrs, end: index + 2, selfClosing: true };
    }
    if (value[index] === "/") {
      index += 1;
      continue;
    }
    const attrMatch = /^[^\s=/>]+/.exec(value.slice(index));
    if (!attrMatch) {
      return null;
    }
    const attrName = attrMatch[0].toLowerCase();
    index += attrMatch[0].length;
    while (index < value.length && /\s/.test(value[index] ?? "")) {
      index += 1;
    }
    let attrValue: string | true = true;
    if (value[index] === "=") {
      index += 1;
      while (index < value.length && /\s/.test(value[index] ?? "")) {
        index += 1;
      }
      const quote = value[index];
      if (quote === '"' || quote === "'") {
        const closing = value.indexOf(quote, index + 1);
        if (closing === -1) {
          return null;
        }
        attrValue = value.slice(index + 1, closing);
        index = closing + 1;
      } else {
        const unquoted = /^[^\s"'=<>`]+/.exec(value.slice(index));
        if (!unquoted) {
          return null;
        }
        attrValue = unquoted[0];
        index += unquoted[0].length;
      }
    }
    if (attrName === "href" || attrName === "align" || attrName === "class") {
      attrs[attrName] = attrValue;
    }
  }
  return null;
}

function firstOpeningTag(value: string): ParsedHtmlTag | null {
  const start = value.search(/\S/);
  if (start === -1 || value[start] !== "<") {
    return null;
  }
  return parseHtmlTag(value, start);
}

function isClosingHtmlTag(value: string, tag: string): boolean {
  const match = /^\s*<\/([A-Za-z][A-Za-z0-9-]*)\s*>\s*$/.exec(value);
  return match !== null && match[1]?.toLowerCase() === tag;
}

function isAllowedOpening(value: string): AllowedOpening | null {
  const parsed = firstOpeningTag(value);
  if (!parsed || parsed.selfClosing) {
    return null;
  }
  const remainder = value.slice(parsed.end);
  const trimmed = remainder.trim();
  if (parsed.tag === "details") {
    if (trimmed === "" || /^<summary(?:\s|>)/i.test(trimmed)) {
      return { tag: "details", attrs: parsed.attrs, remainder };
    }
    return null;
  }
  if (parsed.tag === "div") {
    const screenshots = parsed.attrs.class === "screenshots";
    const centered =
      typeof parsed.attrs.align === "string" &&
      parsed.attrs.align.trim().toLowerCase() === "center";
    if (trimmed === "" && (screenshots || centered)) {
      return { tag: "div", attrs: parsed.attrs, remainder };
    }
    return null;
  }
  if (
    parsed.tag === "a" &&
    trimmed === "" &&
    typeof parsed.attrs.href === "string" &&
    parsed.attrs.href.trim().startsWith("/api/")
  ) {
    return { tag: "a", attrs: parsed.attrs, remainder };
  }
  return null;
}

function makeElement(
  tagName: string,
  children: TreeLike[],
  properties: Record<string, unknown>,
): TreeLike {
  return {
    type: "docsHtmlElement",
    data: { hName: tagName, hProperties: properties },
    children,
  };
}

/**
 * Turns the images of a `<div class="screenshots">` block into an ordered list
 * of captioned steps. The alt text is the caption.
 */
function screenshotSteps(nodes: TreeLike[]): TreeLike {
  const images = nodes
    .flatMap((node) => node.children ?? [])
    .filter((node) => node.type === "image");
  return makeElement(
    "ol",
    images.map((image) =>
      makeElement(
        "li",
        [
          image,
          makeElement("span", [{ type: "text", value: image.alt ?? "" }], {
            ariaHidden: "true",
          }),
        ],
        {},
      ),
    ),
    { className: ["doc-screenshots"] },
  );
}

function parseInlineMarkdown(
  content: string,
  parseBlocks: (text: string) => TreeLike[],
): TreeLike[] {
  const nodes = processHtmlNodes(parseBlocks(content), parseBlocks);
  const inline: TreeLike[] = [];
  for (const node of nodes) {
    if (node.type === "paragraph" && Array.isArray(node.children)) {
      inline.push(...node.children);
    } else {
      inline.push(node);
    }
  }
  return inline;
}

function parseDetailsRemainder(
  remainder: string,
  parseBlocks: (text: string) => TreeLike[],
): TreeLike[] | null {
  if (remainder.trim() === "") {
    return [];
  }
  const start = remainder.search(/\S/);
  if (start === -1 || remainder.slice(0, start).trim() !== "") {
    return null;
  }
  const open = parseHtmlTag(remainder, start);
  if (!open || open.tag !== "summary" || open.selfClosing) {
    return null;
  }
  const rest = remainder.slice(open.end);
  const closeIndex = rest.search(/<\/summary/i);
  if (closeIndex === -1) {
    return null;
  }
  const closeMatch = /^<\/summary\s*>\s*$/i.exec(rest.slice(closeIndex));
  if (!closeMatch) {
    return null;
  }
  const inner = parseInlineMarkdown(rest.slice(0, closeIndex), parseBlocks);
  return [makeElement("summary", inner, {})];
}

function findMatchingClose(
  nodes: TreeLike[],
  openIndex: number,
  tag: string,
): number {
  let depth = 0;
  for (let index = openIndex + 1; index < nodes.length; index += 1) {
    const node = nodes[index];
    if (!node || node.type !== "html" || typeof node.value !== "string") {
      continue;
    }
    if (isClosingHtmlTag(node.value, tag)) {
      if (depth === 0) {
        return index;
      }
      depth -= 1;
      continue;
    }
    const opening = firstOpeningTag(node.value);
    if (opening && opening.tag === tag && !opening.selfClosing) {
      depth += 1;
    }
  }
  return -1;
}

function processHtmlNodes(
  nodes: TreeLike[],
  parseBlocks: (text: string) => TreeLike[],
): TreeLike[] {
  const output: TreeLike[] = [];
  let index = 0;
  while (index < nodes.length) {
    let node = nodes[index];
    if (!node) {
      index += 1;
      continue;
    }
    if (node.type === "html" && typeof node.value === "string") {
      const withoutComments = stripHtmlComments(node.value);
      if (withoutComments.trim() === "") {
        index += 1;
        continue;
      }
      if (withoutComments !== node.value) {
        node = { ...node, value: withoutComments };
      }
      const opening = isAllowedOpening(withoutComments);
      if (opening) {
        const closeIndex = findMatchingClose(nodes, index, opening.tag);
        if (closeIndex !== -1) {
          const inner = processHtmlNodes(
            nodes.slice(index + 1, closeIndex),
            parseBlocks,
          );
          if (opening.tag === "a") {
            const href = opening.attrs.href;
            if (typeof href === "string") {
              output.push({ type: "link", url: href.trim(), children: inner });
              index = closeIndex + 1;
              continue;
            }
          } else if (opening.tag === "details") {
            const leading =
              parseDetailsRemainder(opening.remainder, parseBlocks) ??
              parseBlocks(opening.remainder);
            output.push(makeElement("details", [...leading, ...inner], {}));
            index = closeIndex + 1;
            continue;
          } else if (opening.attrs.class === "screenshots") {
            output.push(screenshotSteps(inner));
            index = closeIndex + 1;
            continue;
          } else {
            output.push(
              makeElement("div", inner, {
                align: "center",
                style: "text-align: center",
              }),
            );
            index = closeIndex + 1;
            continue;
          }
        }
      }
    }
    if (Array.isArray(node.children)) {
      node = {
        ...node,
        children: processHtmlNodes(node.children, parseBlocks),
      };
    }
    output.push(node);
    index += 1;
  }
  return output;
}

export function remarkHtmlElements(parseBlocks: (text: string) => TreeLike[]) {
  return (tree: MdastRoot): void => {
    const root = tree as unknown as TreeLike;
    if (!Array.isArray(root.children)) {
      return;
    }
    root.children = processHtmlNodes(root.children, parseBlocks);
  };
}

function unwrapLinks(node: TreeLike): void {
  const children = node.children ?? [];
  for (let index = 0; index < children.length; index += 1) {
    const child = children[index];
    if (!child) {
      continue;
    }
    const isAnchor =
      child.type === "link" ||
      child.type === "linkReference" ||
      (child.type === "docsHtmlElement" && child.data?.hName === "a");
    if (!isAnchor) {
      unwrapLinks(child);
      continue;
    }
    unwrapLinks(child);
    const replacement = child.children ?? [];
    children.splice(index, 1, ...replacement);
    index += replacement.length - 1;
  }
}

export function remarkFlattenHeadingLinks() {
  return (tree: MdastRoot): void => {
    visitChildren(tree as unknown as TreeLike, (node) => {
      if (node.type === "heading") {
        unwrapLinks(node);
      }
    });
  };
}

const CALLOUT_TYPES: Record<string, string> = {
  NOTE: "info",
  TIP: "idea",
  IMPORTANT: "important",
  WARNING: "warning",
  CAUTION: "error",
};

const CALLOUT_MARKER_RE =
  /^\s*\[!(NOTE|TIP|IMPORTANT|WARNING|CAUTION)\]\s*(.*?)\s*$/i;

export function remarkCallouts() {
  return (tree: MdastRoot): void => {
    visitTree(tree as unknown as TreeLike, (node) => {
      if (node.type !== "blockquote") {
        return;
      }
      const children = node.children ?? [];
      const first = children[0];
      if (!first || first.type !== "paragraph") {
        return;
      }
      const paragraphChildren = first.children ?? [];
      const textNode = paragraphChildren[0];
      if (
        !textNode ||
        textNode.type !== "text" ||
        typeof textNode.value !== "string"
      ) {
        return;
      }

      const newline = textNode.value.indexOf("\n");
      const firstLine =
        newline === -1 ? textNode.value : textNode.value.slice(0, newline);
      const match = CALLOUT_MARKER_RE.exec(firstLine);
      if (!match) {
        return;
      }

      const kind = (match[1] ?? "NOTE").toUpperCase();
      const restOfLine = match[2] ?? "";
      const rest = newline === -1 ? "" : textNode.value.slice(newline + 1);
      const remaining = [restOfLine, rest]
        .filter((part) => part.length > 0)
        .join("\n")
        .replace(/^\n+/, "");

      if (remaining.trim().length > 0) {
        textNode.value = remaining;
      } else {
        paragraphChildren.shift();
        if (paragraphChildren.length === 0) {
          children.shift();
        }
      }

      node.data = {
        ...(node.data ?? {}),
        hName: "Callout",
        hProperties: {
          ...(typeof node.data?.hProperties === "object" &&
          node.data.hProperties !== null
            ? (node.data.hProperties as Record<string, unknown>)
            : {}),
          type: CALLOUT_TYPES[kind] ?? "info",
        },
      };
    });
  };
}

function hastText(node: TreeLike): string {
  if (node.type === "text" && typeof node.value === "string") {
    return node.value;
  }
  return (node.children ?? []).map(hastText).join("");
}

export function rehypeMermaid() {
  return (tree: HastRoot): void => {
    visitTree(tree as unknown as TreeLike, (node) => {
      if (node.type !== "element" || node.tagName !== "pre") {
        return;
      }
      const code = (node.children ?? []).find(
        (child) => child.type === "element" && child.tagName === "code",
      );
      if (!code?.properties) {
        return;
      }
      const className = code.properties.className;
      const classes = Array.isArray(className)
        ? className.map(String)
        : typeof className === "string"
          ? className.split(/\s+/)
          : [];
      if (!classes.includes("language-mermaid")) {
        return;
      }
      const chart = normalizeMermaid(hastText(code));
      node.tagName = "MermaidDiagram";
      node.properties = {
        "data-chart": chart,
        "data-diagram-id": diagramId(chart),
      };
      node.children = [];
    });
  };
}

export function rehypeRawAsText() {
  return (tree: HastRoot): void => {
    visitTree(tree as unknown as TreeLike, (node) => {
      if (node.type === "raw" && typeof node.value === "string") {
        node.type = "text";
      }
    });
  };
}

export function rehypeRewriteDocLinks(options: LinkRewriteOptions) {
  return (tree: HastRoot): void => {
    visitTree(tree as unknown as TreeLike, (node) => {
      if (node.type !== "element" || !node.properties) {
        return;
      }
      if (node.tagName === "a" && typeof node.properties.href === "string") {
        node.properties.href = rewriteDocHref(node.properties.href, options);
      } else if (
        node.tagName === "img" &&
        typeof node.properties.src === "string"
      ) {
        node.properties.src = rewriteAssetSrc(node.properties.src, options);
      }
    });
  };
}
