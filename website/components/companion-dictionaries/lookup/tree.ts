export type AllowedDefinitionTag =
  | "p"
  | "b"
  | "strong"
  | "i"
  | "em"
  | "u"
  | "s"
  | "ol"
  | "ul"
  | "li"
  | "dl"
  | "dt"
  | "dd"
  | "sub"
  | "sup"
  | "small"
  | "big"
  | "code"
  | "br"
  | "span";

export type ListStyleType =
  | "disc"
  | "circle"
  | "square"
  | "decimal"
  | "lower-alpha"
  | "upper-alpha"
  | "lower-roman"
  | "upper-roman"
  | "none";

export type SourceTextNode = {
  type: "text";
  text: string;
};

export type SourceElementNode = {
  type: "element";
  tag: string;
  attributes?: Record<string, string>;
  children: DefinitionSourceNode[];
};

export type DefinitionSourceNode = SourceTextNode | SourceElementNode;

export type DefinitionTextNode = {
  kind: "text";
  text: string;
};

export type DefinitionWordNode = {
  kind: "word";
  word: string;
  index: number;
};

export type DefinitionPlaceholderNode = {
  kind: "placeholder";
};

export type DefinitionElementNode = {
  kind: "element";
  tag: AllowedDefinitionTag;
  listStyleType?: ListStyleType;
  unstyled?: boolean;
  children: DefinitionNode[];
};

export type DefinitionNode =
  | DefinitionTextNode
  | DefinitionWordNode
  | DefinitionPlaceholderNode
  | DefinitionElementNode;

const ALLOWED_TAGS: Record<string, true> = {
  p: true,
  b: true,
  strong: true,
  i: true,
  em: true,
  u: true,
  s: true,
  ol: true,
  ul: true,
  li: true,
  dl: true,
  dt: true,
  dd: true,
  sub: true,
  sup: true,
  small: true,
  big: true,
  code: true,
  br: true,
  span: true,
};

const DROPPED_CONTENT_TAGS: Record<string, true> = {
  script: true,
  style: true,
};

const PLACEHOLDER_TAGS: Record<string, true> = {
  svg: true,
  img: true,
};

const LIST_STYLE_TYPES: Record<string, true> = {
  disc: true,
  circle: true,
  square: true,
  decimal: true,
  "lower-alpha": true,
  "upper-alpha": true,
  "lower-roman": true,
  "upper-roman": true,
  none: true,
};

const WORD_PATTERN = /[\p{L}][\p{L}\p{M}\p{N}'’\-]*/gu;

type WordSegment = {
  text: string;
  word: boolean;
};

function appendNodes(target: DefinitionNode[], nodes: DefinitionNode[]) {
  for (const node of nodes) {
    target.push(node);
  }
}

function isJoinSegment(segment: WordSegment | undefined): boolean {
  return (
    segment !== undefined &&
    !segment.word &&
    (segment.text === "-" || segment.text === "'" || segment.text === "’")
  );
}

function mergeWordSegments(segments: WordSegment[]): WordSegment[] {
  const merged: WordSegment[] = [];
  let index = 0;
  while (index < segments.length) {
    const current = segments[index];
    if (current === undefined || !current.word) {
      if (current !== undefined) merged.push(current);
      index += 1;
      continue;
    }
    let text = current.text;
    let next = index + 1;
    while (
      next + 1 < segments.length &&
      isJoinSegment(segments[next]) &&
      segments[next + 1]?.word === true
    ) {
      const separator = segments[next];
      const following = segments[next + 1];
      if (separator === undefined || following === undefined) break;
      text += separator.text + following.text;
      next += 2;
    }
    merged.push({ text, word: true });
    index = next;
  }
  return merged;
}

function regexWordSegments(text: string): WordSegment[] {
  const segments: WordSegment[] = [];
  let last = 0;
  for (const match of text.matchAll(WORD_PATTERN)) {
    const start = match.index ?? 0;
    if (start > last) {
      segments.push({ text: text.slice(last, start), word: false });
    }
    segments.push({ text: match[0], word: true });
    last = start + match[0].length;
  }
  if (last < text.length) {
    segments.push({ text: text.slice(last), word: false });
  }
  return segments;
}

function wordSegments(text: string): WordSegment[] {
  if (typeof Intl.Segmenter !== "function") {
    return regexWordSegments(text);
  }
  const segmenter = new Intl.Segmenter(undefined, { granularity: "word" });
  const segments: WordSegment[] = [];
  for (const part of segmenter.segment(text)) {
    segments.push({ text: part.segment, word: part.isWordLike === true });
  }
  return mergeWordSegments(segments);
}

function pushText(nodes: DefinitionNode[], text: string) {
  if (!text) return;
  const previous = nodes[nodes.length - 1];
  if (previous?.kind === "text") {
    previous.text += text;
    return;
  }
  nodes.push({ kind: "text", text });
}

function splitText(
  text: string,
  startIndex: number,
): { nodes: DefinitionNode[]; nextIndex: number } {
  const nodes: DefinitionNode[] = [];
  let nextIndex = startIndex;
  for (const segment of wordSegments(text)) {
    if (segment.word) {
      nodes.push({ kind: "word", word: segment.text, index: nextIndex });
      nextIndex += 1;
    } else {
      pushText(nodes, segment.text);
    }
  }
  return { nodes, nextIndex };
}

function checkedListStyleType(
  source: SourceElementNode,
): ListStyleType | undefined {
  if (source.tag.toLowerCase() !== "ol" && source.tag.toLowerCase() !== "ul") {
    return undefined;
  }
  let found: string | undefined;
  for (const declaration of (source.attributes?.style ?? "").split(";")) {
    const colon = declaration.indexOf(":");
    if (colon < 0) continue;
    if (
      declaration.slice(0, colon).trim().toLowerCase() !== "list-style-type"
    ) {
      continue;
    }
    found = declaration
      .slice(colon + 1)
      .trim()
      .toLowerCase();
  }
  return found !== undefined && LIST_STYLE_TYPES[found] === true
    ? (found as ListStyleType)
    : undefined;
}

function sanitizeList(source: SourceElementNode): DefinitionElementNode {
  const tag = source.tag.toLowerCase() === "ul" ? "ul" : "ol";
  const listStyleType = checkedListStyleType(source);
  const items: DefinitionNode[] = [];
  for (const child of source.children) {
    if (child.type === "text") {
      if (!child.text.trim()) continue;
      items.push({
        kind: "element",
        tag: "li",
        unstyled: true,
        children: [{ kind: "text", text: child.text }],
      });
      continue;
    }
    const childTag = child.tag.toLowerCase();
    if (DROPPED_CONTENT_TAGS[childTag] === true) continue;
    if (childTag === "li") {
      appendNodes(items, sanitizeNode(child));
      continue;
    }
    if (childTag === "ol" || childTag === "ul") {
      const nested = sanitizeList(child);
      const previous = items[items.length - 1];
      if (
        previous !== undefined &&
        previous.kind === "element" &&
        previous.tag === "li"
      ) {
        previous.children.push(nested);
      } else {
        items.push({
          kind: "element",
          tag: "li",
          unstyled: true,
          children: [nested],
        });
      }
      continue;
    }
    const sanitized = sanitizeNode(child);
    if (sanitized.length > 0) {
      items.push({
        kind: "element",
        tag: "li",
        unstyled: true,
        children: sanitized,
      });
    }
  }
  return {
    kind: "element",
    tag,
    ...(listStyleType === undefined ? {} : { listStyleType }),
    children: items,
  };
}

function sanitizeNode(source: DefinitionSourceNode): DefinitionNode[] {
  if (source.type === "text") {
    if (!source.text) return [];
    return [{ kind: "text", text: source.text }];
  }
  const tag = source.tag.toLowerCase();
  if (DROPPED_CONTENT_TAGS[tag] === true) return [];
  if (PLACEHOLDER_TAGS[tag] === true) return [{ kind: "placeholder" }];
  if (tag === "ol" || tag === "ul") return [sanitizeList(source)];
  if (ALLOWED_TAGS[tag] !== true) {
    const unwrapped: DefinitionNode[] = [];
    for (const child of source.children) {
      appendNodes(unwrapped, sanitizeNode(child));
    }
    return unwrapped;
  }
  const children: DefinitionNode[] = [];
  for (const child of source.children) {
    appendNodes(children, sanitizeNode(child));
  }
  return [
    {
      kind: "element",
      tag: tag as AllowedDefinitionTag,
      children,
    },
  ];
}

/**
 * Sanitizes a parsed dictionary body into a fixed element set.
 *
 * Dictionary bodies are untrusted. They are parsed with `DOMParser`, which
 * runs no script and loads nothing, then rebuilt as React elements from a
 * fixed list: `p b strong i em u s ol ul li dl dt dd sub sup small big code br
 * span`. No attribute is copied except a checked `list-style-type`. Other
 * elements keep only their text; `script` and `style` are dropped together
 * with their content, and `svg` and `img` become a placeholder. A list placed
 * directly inside a list moves into the item before it. A drawing in a
 * definition, such as an SVG formula, shows the placeholder. Words are split
 * from the sanitized nodes for lookup taps, so a definition cannot inject HTML,
 * an event handler, a remote image or a `javascript:` link.
 */
export function sanitizeDefinitionSource(
  source: DefinitionSourceNode[],
): DefinitionNode[] {
  const nodes: DefinitionNode[] = [];
  for (const node of source) {
    appendNodes(nodes, sanitizeNode(node));
  }
  return nodes;
}

function splitNodes(
  nodes: DefinitionNode[],
  startIndex: number,
): { nodes: DefinitionNode[]; nextIndex: number } {
  const result: DefinitionNode[] = [];
  let nextIndex = startIndex;
  for (const node of nodes) {
    if (node.kind === "text") {
      const split = splitText(node.text, nextIndex);
      appendNodes(result, split.nodes);
      nextIndex = split.nextIndex;
      continue;
    }
    if (node.kind === "element") {
      const children = splitNodes(node.children, nextIndex);
      result.push({ ...node, children: children.nodes });
      nextIndex = children.nextIndex;
      continue;
    }
    result.push(node);
  }
  return { nodes: result, nextIndex };
}

const BLOCK_TAGS: Record<string, true> = {
  p: true,
  ol: true,
  ul: true,
  dl: true,
  dt: true,
  dd: true,
  li: true,
};

function hasInlineContent(nodes: DefinitionNode[]): boolean {
  return nodes.some((node) => {
    if (node.kind === "text") return node.text.trim() !== "";
    if (node.kind === "word" || node.kind === "placeholder") return true;
    return BLOCK_TAGS[node.tag] !== true;
  });
}

function wrapTopLevelInline(nodes: DefinitionNode[]): DefinitionNode[] {
  const wrapped: DefinitionNode[] = [];
  let run: DefinitionNode[] = [];
  const flush = () => {
    if (run.length === 0) return;
    if (hasInlineContent(run)) {
      wrapped.push({ kind: "element", tag: "p", children: run });
    }
    run = [];
  };
  for (const node of nodes) {
    if (node.kind === "element" && BLOCK_TAGS[node.tag] === true) {
      flush();
      wrapped.push(node);
      continue;
    }
    run.push(node);
  }
  flush();
  return wrapped;
}

export function splitDefinitionWords(
  nodes: DefinitionNode[],
): DefinitionNode[] {
  return splitNodes(nodes, 0).nodes;
}

export function buildDefinitionTree(
  source: DefinitionSourceNode[],
): DefinitionNode[] {
  return wrapTopLevelInline(
    splitDefinitionWords(sanitizeDefinitionSource(source)),
  );
}

export function buildPlainDefinition(body: string): DefinitionNode[] {
  return splitText(body, 0).nodes;
}

export function domToDefinitionSource(root: Node): DefinitionSourceNode[] {
  const nodes: DefinitionSourceNode[] = [];
  for (const child of Array.from(root.childNodes)) {
    if (child.nodeType === 3) {
      const text = child.textContent ?? "";
      if (text) nodes.push({ type: "text", text });
      continue;
    }
    if (child.nodeType !== 1) continue;
    const element = child as Element;
    const tag = element.tagName.toLowerCase();
    const attributes: Record<string, string> = {};
    for (const attribute of Array.from(element.attributes)) {
      attributes[attribute.name.toLowerCase()] = attribute.value;
    }
    const shortCircuit =
      DROPPED_CONTENT_TAGS[tag] === true || PLACEHOLDER_TAGS[tag] === true;
    nodes.push({
      type: "element",
      tag,
      attributes,
      children: shortCircuit ? [] : domToDefinitionSource(element),
    });
  }
  return nodes;
}

function normalizeSpaces(text: string): string {
  return text.replace(/\s+/g, " ").trim();
}

function nodeText(node: DefinitionNode): string {
  if (node.kind === "text") return node.text;
  if (node.kind === "word") return node.word;
  if (node.kind === "placeholder") return "";
  return node.children.map(nodeText).join("");
}

function collectTagTexts(
  nodes: DefinitionNode[],
  tag: AllowedDefinitionTag,
  found: string[],
) {
  for (const node of nodes) {
    if (node.kind !== "element") continue;
    if (node.tag === tag) {
      const text = normalizeSpaces(nodeText(node));
      if (text) found.push(text);
      continue;
    }
    collectTagTexts(node.children, tag, found);
  }
}

export function sensesFromDefinitionSource(
  source: DefinitionSourceNode[],
): string[] {
  const nodes = sanitizeDefinitionSource(source);
  const listItems: string[] = [];
  collectTagTexts(nodes, "li", listItems);
  if (listItems.length > 0) return listItems.slice(0, 2);
  const paragraphs: string[] = [];
  collectTagTexts(nodes, "p", paragraphs);
  if (paragraphs.length > 0) return paragraphs.slice(0, 2);
  const text = normalizeSpaces(nodes.map(nodeText).join(""));
  return text ? [text] : [];
}

export function sensesFromPlainText(body: string): string[] {
  return body
    .split(/\r?\n/)
    .map(normalizeSpaces)
    .filter((line) => line !== "")
    .slice(0, 2);
}
