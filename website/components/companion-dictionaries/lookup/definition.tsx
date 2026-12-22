"use client";

import { cn } from "@cloudflare/kumo";
import { useTranslations } from "next-intl";
import {
  useId,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
  type KeyboardEvent as ReactKeyboardEvent,
  type MouseEvent as ReactMouseEvent,
  type PointerEvent as ReactPointerEvent,
  type ReactNode,
} from "react";
import {
  buildDefinitionTree,
  buildPlainDefinition,
  domToDefinitionSource,
  sensesFromDefinitionSource,
  sensesFromPlainText,
  type DefinitionNode,
} from "./tree";

export type PreviewAnchor = {
  top: number;
  left: number;
  bottom: number;
  right: number;
  width: number;
  height: number;
};

export type PreviewRequest = {
  word: string;
  originDictionaryId: string;
  anchor: PreviewAnchor;
  source: "mouse" | "touch" | "keyboard";
};

function rectOf(element: HTMLElement): PreviewAnchor {
  const rect = element.getBoundingClientRect();
  return {
    top: rect.top,
    left: rect.left,
    bottom: rect.bottom,
    right: rect.right,
    width: rect.width,
    height: rect.height,
  };
}

export function hasTextSelection(): boolean {
  if (typeof window === "undefined") return false;
  const selection = window.getSelection();
  return Boolean(
    selection && !selection.isCollapsed && selection.toString().trim(),
  );
}

/**
 * Parses a dictionary body for the word preview with `DOMParser`, which runs
 * no script and loads nothing, then sanitizes it with the same rules as the
 * definition view.
 */
export function previewSensesForBody(body: string): string[] {
  const parsed = new DOMParser().parseFromString(body, "text/html");
  if (parsed.body.querySelector("*") === null) {
    return sensesFromPlainText(body);
  }
  return sensesFromDefinitionSource(domToDefinitionSource(parsed.body));
}

/**
 * Renders an untrusted dictionary body as React elements.
 *
 * The body is parsed with `DOMParser`, which runs no script and loads nothing,
 * and sanitized into the fixed element set in `tree.ts`. No attribute is
 * copied except a checked `list-style-type`, so no HTML, event handler, remote
 * image or `javascript:` link gets through. A body with no markup, such as one
 * from a Manually added dictionary, is shown as plain text with its line
 * breaks kept.
 */
export function DefinitionBody({
  body,
  onLookup,
  onWordHover,
  onWordLeave,
  onWordClick,
  onPreviewDismiss,
  previewWord,
  originDictionaryId = "",
  className,
}: {
  body: string;
  onLookup?: (word: string) => void;
  onWordHover?: (
    word: string,
    anchor: PreviewAnchor,
    originDictionaryId: string,
  ) => void;
  onWordLeave?: () => void;
  onWordClick?: (request: PreviewRequest) => void;
  onPreviewDismiss?: () => void;
  previewWord?: string | null;
  originDictionaryId?: string;
  className?: string;
}) {
  const t = useTranslations("companion.dictionaries");
  const mounted = useSyncExternalStore(
    () => () => {},
    () => true,
    () => false,
  );
  const containerRef = useRef<HTMLDivElement>(null);
  const hoveredWordRef = useRef<HTMLElement | null>(null);
  const pointerTypeRef = useRef<string | null>(null);
  const idPrefix = useId();
  const [activeWordIndex, setActiveWordIndex] = useState(0);
  const [keyboardFocus, setKeyboardFocus] = useState(false);

  const parsed = useMemo(() => {
    if (!mounted) return null;
    const document = new DOMParser().parseFromString(body, "text/html");
    const hasMarkup = document.body.querySelector("*") !== null;
    return hasMarkup
      ? {
          plain: false,
          nodes: buildDefinitionTree(domToDefinitionSource(document.body)),
        }
      : { plain: true, nodes: buildPlainDefinition(body) };
  }, [mounted, body]);

  function wordFromTarget(target: EventTarget | null): HTMLElement | null {
    if (!(target instanceof Element)) return null;
    const node = target.closest<HTMLElement>("[data-lookup-word]");
    if (!node || !containerRef.current?.contains(node)) return null;
    return node;
  }

  function onPointerMove(event: ReactPointerEvent<HTMLDivElement>) {
    if (event.pointerType === "touch") return;
    pointerTypeRef.current = null;
    const node = wordFromTarget(event.target);
    if (!node) {
      if (hoveredWordRef.current) {
        hoveredWordRef.current = null;
        onWordLeave?.();
      }
      return;
    }
    if (hoveredWordRef.current === node) return;
    hoveredWordRef.current = node;
    if (hasTextSelection()) return;
    onWordHover?.(
      node.dataset.lookupWord ?? "",
      rectOf(node),
      originDictionaryId,
    );
  }

  function onMouseLeave() {
    if (!hoveredWordRef.current) return;
    hoveredWordRef.current = null;
    onWordLeave?.();
  }

  function onMouseOut(event: ReactMouseEvent<HTMLDivElement>) {
    const node = wordFromTarget(event.target);
    if (!node) return;
    if (
      event.relatedTarget instanceof Node &&
      node.contains(event.relatedTarget)
    ) {
      return;
    }
    hoveredWordRef.current = null;
    onWordLeave?.();
  }

  function onPointerDown(event: ReactPointerEvent<HTMLDivElement>) {
    pointerTypeRef.current = event.pointerType;
  }

  function onClick(event: ReactMouseEvent<HTMLDivElement>) {
    const node = wordFromTarget(event.target);
    if (!node) return;
    if (hasTextSelection()) return;
    const word = node.dataset.lookupWord ?? "";
    const source = pointerTypeRef.current === "touch" ? "touch" : "mouse";
    pointerTypeRef.current = null;

    if (!word) return;
    onWordClick?.({
      word,
      originDictionaryId,
      anchor: rectOf(node),
      source,
    });
  }

  function onKeyDown(event: ReactKeyboardEvent<HTMLDivElement>) {
    const nodes = Array.from(
      containerRef.current?.querySelectorAll<HTMLElement>(
        "[data-lookup-word]",
      ) ?? [],
    );
    if (nodes.length === 0) return;
    if (event.key === "ArrowRight" || event.key === "ArrowLeft") {
      event.preventDefault();
      const step = event.key === "ArrowRight" ? 1 : -1;
      setActiveWordIndex((current) => {
        const start = Math.min(current, nodes.length - 1);
        return (start + step + nodes.length) % nodes.length;
      });
      return;
    }
    const node = nodes[Math.min(activeWordIndex, nodes.length - 1)];
    const value = node?.dataset.lookupWord;
    if (!value) return;
    if (event.key === "Enter") {
      event.preventDefault();
      if (previewWord && previewWord.toLowerCase() === value.toLowerCase()) {
        onLookup?.(value);
      } else if (node) {
        onWordClick?.({
          word: value,
          originDictionaryId,
          anchor: rectOf(node),
          source: "keyboard",
        });
      }
    } else if (event.key === "Escape") {
      event.preventDefault();
      onPreviewDismiss?.();
    }
  }

  function renderNode(node: DefinitionNode, key: string): ReactNode {
    if (node.kind === "text") return node.text;
    if (node.kind === "word") {
      const active = keyboardFocus && node.index === activeWordIndex;
      return (
        <span
          className={cn(
            "-mx-0.5 cursor-pointer rounded-sm px-0.5 select-text hover:underline hover:decoration-kumo-line hover:underline-offset-2",
            active && "bg-kumo-tint underline underline-offset-2",
          )}
          data-lookup-index={node.index}
          data-lookup-word={node.word}
          key={key}
        >
          {node.word}
        </span>
      );
    }
    if (node.kind === "placeholder") {
      return (
        <span
          className="mx-0.5 inline-block rounded bg-kumo-tint px-1 text-xs text-kumo-subtle"
          data-definition-placeholder=""
          key={key}
        >
          {t("lookup.graphicOmitted")}
        </span>
      );
    }
    const children = node.children.map((child, index) =>
      renderNode(child, `${key}-${index}`),
    );
    switch (node.tag) {
      case "p":
        return <p key={key}>{children}</p>;
      case "b":
      case "strong":
        return (
          <b className="font-medium" key={key}>
            {children}
          </b>
        );
      case "i":
      case "em":
        return <i key={key}>{children}</i>;
      case "u":
        return <u key={key}>{children}</u>;
      case "s":
        return <s key={key}>{children}</s>;
      case "ol":
      case "ul": {
        const tag = node.tag;
        const style = node.listStyleType
          ? { listStyleType: node.listStyleType }
          : undefined;
        const className = cn(
          "my-1 space-y-1 pl-5 marker:text-kumo-subtle",
          node.listStyleType === undefined &&
            (tag === "ol" ? "list-decimal" : "list-disc"),
        );
        return tag === "ol" ? (
          <ol className={className} key={key} style={style}>
            {children}
          </ol>
        ) : (
          <ul className={className} key={key} style={style}>
            {children}
          </ul>
        );
      }
      case "li":
        return (
          <li className={node.unstyled ? "list-none" : "pl-0.5"} key={key}>
            {children}
          </li>
        );
      case "dl":
        return (
          <dl className="m-0 grid gap-1" key={key}>
            {children}
          </dl>
        );
      case "dt":
        return (
          <dt className="font-medium" key={key}>
            {children}
          </dt>
        );
      case "dd":
        return (
          <dd className="m-0 text-kumo-strong" key={key}>
            {children}
          </dd>
        );
      case "sub":
        return <sub key={key}>{children}</sub>;
      case "sup":
        return <sup key={key}>{children}</sup>;
      case "small":
        return (
          <small className="text-xs text-kumo-subtle" key={key}>
            {children}
          </small>
        );
      case "big":
        return (
          <big className="text-[1.05em]" key={key}>
            {children}
          </big>
        );
      case "code":
        return (
          <code
            className="rounded bg-kumo-tint px-1 font-mono text-[0.9em]"
            key={key}
          >
            {children}
          </code>
        );
      case "br":
        return <br key={key} />;
      case "span":
        return <span key={key}>{children}</span>;
    }
  }

  if (!mounted || parsed === null) return null;

  const content = parsed.plain ? (
    <div className="whitespace-pre-wrap">
      {parsed.nodes.map((node, index) =>
        renderNode(node, `${idPrefix}-${index}`),
      )}
    </div>
  ) : (
    parsed.nodes.map((node, index) => renderNode(node, `${idPrefix}-${index}`))
  );

  return (
    <div
      aria-label={t("lookup.definitionLabel")}
      className={cn(
        "rounded-sm text-sm leading-6 text-kumo-default focus-visible:ring-2 focus-visible:ring-kumo-focus focus-visible:outline-none",
        parsed.plain ? undefined : "grid gap-2",
        className,
      )}
      onBlur={() => setKeyboardFocus(false)}
      onClick={onClick}
      onFocus={(event) => {
        setKeyboardFocus(event.currentTarget.matches(":focus-visible"));
      }}
      onKeyDown={onKeyDown}
      onMouseLeave={onMouseLeave}
      onMouseOut={onMouseOut}
      onPointerCancel={() => {
        pointerTypeRef.current = null;
      }}
      onPointerDown={onPointerDown}
      onPointerLeave={onMouseLeave}
      onPointerMove={onPointerMove}
      ref={containerRef}
      role="group"
      tabIndex={0}
    >
      {content}
    </div>
  );
}
