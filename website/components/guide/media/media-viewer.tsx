"use client";

import { Button } from "@cloudflare/kumo/components/button";
import { Dialog } from "@cloudflare/kumo/primitives/dialog";
import {
  ArrowsInIcon,
  MagnifyingGlassMinusIcon,
  MagnifyingGlassPlusIcon,
  XIcon,
} from "@phosphor-icons/react";
import { useTranslations } from "next-intl";
import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type PointerEvent as ReactPointerEvent,
  type RefObject,
} from "react";

export type ViewerMedia =
  | { kind: "image"; src: string; alt?: string }
  | { kind: "diagram"; svg: string };

export type MediaViewerProps = {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  media: ViewerMedia;
  triggerRef?: RefObject<HTMLElement | null>;
};

const MIN_ZOOM = 0.5;
const MAX_ZOOM = 8;
const ZOOM_STEP = 1.25;
const VIEWPORT_PADDING = 24;
const PAN_STEP = 48;

type ViewState = { scale: number; tx: number; ty: number };
type NaturalSize = { src: string; width: number; height: number };

const useIsoLayoutEffect =
  typeof window === "undefined" ? useEffect : useLayoutEffect;

function clampZoom(scale: number): number {
  return Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, scale));
}

function svgAspectRatio(svg: string): number | null {
  const viewBox = svg.match(/<svg\b[^>]*\bviewBox=["']([^"']+)["']/i);
  if (viewBox) {
    const parts = viewBox[1]
      ?.trim()
      .split(/[\s,]+/)
      .map(Number);
    if (parts?.length === 4 && parts[2] > 0 && parts[3] > 0) {
      return parts[2] / parts[3];
    }
  }
  const width = svg.match(/<svg\b[^>]*\bwidth=["']([\d.]+)(?:px)?["']/i);
  const height = svg.match(/<svg\b[^>]*\bheight=["']([\d.]+)(?:px)?["']/i);
  if (width && height) {
    const w = Number(width[1]);
    const h = Number(height[1]);
    if (w > 0 && h > 0) {
      return w / h;
    }
  }
  return null;
}

/** Mermaid reuses ids and marker references; the dialog copy needs its own. */
function prepareDialogSvg(svg: string, suffix: string): string {
  const idMap = new Map<string, string>();
  const idPattern = /(\sid=["'])([^"']+)(["'])/g;
  for (const match of svg.matchAll(idPattern)) {
    const oldId = match[2];
    if (oldId && !idMap.has(oldId)) {
      idMap.set(oldId, `${oldId}-${suffix}`);
    }
  }
  if (idMap.size === 0) {
    return svg;
  }

  let result = svg.replace(
    idPattern,
    (_match, before: string, oldId: string, quote: string) =>
      `${before}${idMap.get(oldId) ?? oldId}${quote}`,
  );

  const ids = [...idMap.keys()].sort((a, b) => b.length - a.length);
  for (const oldId of ids) {
    const escaped = oldId.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
    result = result.replace(
      new RegExp(`#${escaped}(?![A-Za-z0-9_-])`, "g"),
      () => `#${idMap.get(oldId)}`,
    );
  }

  const openTag = result.match(/<svg\b[^>]*>/i);
  if (openTag?.index === undefined) {
    return result;
  }
  let tag = openTag[0];
  tag = tag.replace(
    /\sstyle=("([^"]*)"|'([^']*)')/gi,
    (_match, _quoted: string, doubleValue?: string, singleValue?: string) => {
      const cleaned = (doubleValue ?? singleValue ?? "")
        .replace(/(?:^|;)\s*max-width\s*:[^;]+/gi, "")
        .trim();
      return cleaned ? ` style="${cleaned}"` : "";
    },
  );
  tag = tag.replace(/\swidth=("[^"]*"|'[^']*')/gi, "");
  tag = tag.replace(/\sheight=("[^"]*"|'[^']*')/gi, "");
  tag = tag.replace(/\spreserveAspectRatio=("[^"]*"|'[^']*')/gi, "");
  tag = tag.replace(
    /^<svg\b/i,
    '<svg width="100%" height="100%" preserveAspectRatio="xMidYMid meet"',
  );
  return (
    result.slice(0, openTag.index) +
    tag +
    result.slice(openTag.index + openTag[0].length)
  );
}

export function MediaViewer({
  open,
  onOpenChange,
  media,
  triggerRef,
}: MediaViewerProps) {
  const t = useTranslations("guideMedia");
  const portalRef = useRef<HTMLDivElement | null>(null);
  const [portalContainer, setPortalContainer] = useState<HTMLDivElement | null>(
    null,
  );
  const [viewportElement, setViewportElement] = useState<HTMLDivElement | null>(
    null,
  );
  const [viewport, setViewport] = useState({ width: 0, height: 0 });
  const [view, setView] = useState<ViewState>({ scale: 1, tx: 0, ty: 0 });
  const [natural, setNatural] = useState<NaturalSize | null>(null);
  const viewRef = useRef(view);
  const pointersRef = useRef(new Map<number, { x: number; y: number }>());
  const dragRef = useRef<{
    startX: number;
    startY: number;
    tx: number;
    ty: number;
  } | null>(null);
  const pinchRef = useRef<{
    dist: number;
    midX: number;
    midY: number;
    scale: number;
    tx: number;
    ty: number;
    cx: number;
    cy: number;
  } | null>(null);

  const currentSrc = media.kind === "image" ? media.src : "";
  const imageNatural = natural?.src === currentSrc ? natural : null;

  useEffect(() => {
    viewRef.current = view;
  }, [view]);

  const anchorRef = useCallback((node: HTMLSpanElement | null) => {
    if (!node || portalRef.current) {
      return;
    }
    const element = document.createElement("div");
    element.setAttribute("data-media-viewer-portal", "");
    element.style.position = "fixed";
    element.style.inset = "0";
    element.style.zIndex = "60";
    element.style.display = "none";
    document.body.appendChild(element);
    portalRef.current = element;
    setPortalContainer(element);
  }, []);

  useEffect(() => {
    return () => {
      portalRef.current?.remove();
      portalRef.current = null;
    };
  }, []);

  useIsoLayoutEffect(() => {
    if (portalRef.current) {
      portalRef.current.style.display = open ? "block" : "none";
    }
  }, [open]);

  const handleOpenChange = useCallback(
    (next: boolean) => {
      pointersRef.current.clear();
      dragRef.current = null;
      pinchRef.current = null;
      if (!next) {
        setView({ scale: 1, tx: 0, ty: 0 });
        const trigger = triggerRef?.current;
        window.setTimeout(() => trigger?.focus(), 0);
      }
      onOpenChange(next);
    },
    [onOpenChange, triggerRef],
  );

  useEffect(() => {
    if (!open || !viewportElement) {
      return;
    }
    const update = () => {
      setViewport({
        width: viewportElement.clientWidth,
        height: viewportElement.clientHeight,
      });
    };
    update();
    const observer = new ResizeObserver(update);
    observer.observe(viewportElement);
    return () => observer.disconnect();
  }, [open, viewportElement]);

  useEffect(() => {
    const element = viewportElement;
    if (!open || !element) {
      return;
    }
    const onWheel = (event: WheelEvent) => {
      event.preventDefault();
      const rect = element.getBoundingClientRect();
      const ax = event.clientX - rect.left;
      const ay = event.clientY - rect.top;
      const factor = Math.exp(-event.deltaY * 0.0015);
      setView((current) => {
        const nextScale = clampZoom(current.scale * factor);
        const k = nextScale / current.scale;
        const cx = rect.width / 2;
        const cy = rect.height / 2;
        return {
          scale: nextScale,
          tx: k * current.tx + (1 - k) * (ax - cx),
          ty: k * current.ty + (1 - k) * (ay - cy),
        };
      });
    };
    element.addEventListener("wheel", onWheel, { passive: false });
    return () => element.removeEventListener("wheel", onWheel);
  }, [open, viewportElement]);

  const zoomBy = useCallback((factor: number) => {
    setView((current) => {
      const nextScale = clampZoom(current.scale * factor);
      const k = nextScale / current.scale;
      return {
        scale: nextScale,
        tx: k * current.tx,
        ty: k * current.ty,
      };
    });
  }, []);

  useEffect(() => {
    if (!open) {
      return;
    }
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.ctrlKey || event.metaKey || event.altKey) {
        return;
      }
      if (event.key === "Escape") {
        event.preventDefault();
        event.stopPropagation();
        handleOpenChange(false);
        return;
      }
      if (event.key === "+" || event.key === "=") {
        event.preventDefault();
        event.stopPropagation();
        zoomBy(ZOOM_STEP);
        return;
      }
      if (event.key === "-" || event.key === "_") {
        event.preventDefault();
        event.stopPropagation();
        zoomBy(1 / ZOOM_STEP);
        return;
      }
      if (event.key === "0") {
        event.preventDefault();
        event.stopPropagation();
        setView({ scale: 1, tx: 0, ty: 0 });
        return;
      }
      const pan: Record<string, [number, number]> = {
        ArrowLeft: [-PAN_STEP, 0],
        ArrowRight: [PAN_STEP, 0],
        ArrowUp: [0, -PAN_STEP],
        ArrowDown: [0, PAN_STEP],
      };
      const delta = pan[event.key];
      if (delta) {
        event.preventDefault();
        event.stopPropagation();
        setView((current) => ({
          ...current,
          tx: current.tx + delta[0],
          ty: current.ty + delta[1],
        }));
      }
    };
    window.addEventListener("keydown", onKeyDown, true);
    return () => window.removeEventListener("keydown", onKeyDown, true);
  }, [handleOpenChange, open, zoomBy]);

  const dialogSvg = useMemo(() => {
    if (media.kind !== "diagram") {
      return "";
    }
    return prepareDialogSvg(media.svg, "viewer");
  }, [media]);

  const aspect = useMemo(() => {
    if (media.kind === "diagram") {
      return svgAspectRatio(media.svg);
    }
    if (imageNatural && imageNatural.width > 0 && imageNatural.height > 0) {
      return imageNatural.width / imageNatural.height;
    }
    return null;
  }, [imageNatural, media]);

  const base = useMemo(() => {
    if (!aspect || viewport.width === 0 || viewport.height === 0) {
      return null;
    }
    const availableWidth = Math.max(64, viewport.width - VIEWPORT_PADDING * 2);
    const availableHeight = Math.max(
      64,
      viewport.height - VIEWPORT_PADDING * 2,
    );
    let width = availableWidth;
    let height = width / aspect;
    if (height > availableHeight) {
      height = availableHeight;
      width = height * aspect;
    }
    return { width, height };
  }, [aspect, viewport]);

  function beginPinch(element: HTMLDivElement) {
    const points = [...pointersRef.current.values()];
    if (points.length < 2) {
      return;
    }
    const [a, b] = points;
    const current = viewRef.current;
    pinchRef.current = {
      dist: Math.hypot(a.x - b.x, a.y - b.y) || 1,
      midX: (a.x + b.x) / 2,
      midY: (a.y + b.y) / 2,
      scale: current.scale,
      tx: current.tx,
      ty: current.ty,
      cx: element.clientWidth / 2,
      cy: element.clientHeight / 2,
    };
  }

  function handlePointerDown(event: ReactPointerEvent<HTMLDivElement>) {
    if (event.pointerType === "mouse" && event.button !== 0) {
      return;
    }
    event.preventDefault();
    event.currentTarget.setPointerCapture(event.pointerId);
    const rect = event.currentTarget.getBoundingClientRect();
    const point = {
      x: event.clientX - rect.left,
      y: event.clientY - rect.top,
    };
    pointersRef.current.set(event.pointerId, point);
    if (pointersRef.current.size === 1) {
      dragRef.current = {
        startX: point.x,
        startY: point.y,
        tx: viewRef.current.tx,
        ty: viewRef.current.ty,
      };
      pinchRef.current = null;
    } else if (pointersRef.current.size === 2) {
      dragRef.current = null;
      beginPinch(event.currentTarget);
    }
  }

  function handlePointerMove(event: ReactPointerEvent<HTMLDivElement>) {
    if (!pointersRef.current.has(event.pointerId)) {
      return;
    }
    const rect = event.currentTarget.getBoundingClientRect();
    const point = {
      x: event.clientX - rect.left,
      y: event.clientY - rect.top,
    };
    pointersRef.current.set(event.pointerId, point);

    if (pointersRef.current.size >= 2 && pinchRef.current) {
      const points = [...pointersRef.current.values()];
      const [a, b] = points;
      const dist = Math.hypot(a.x - b.x, a.y - b.y) || 1;
      const midX = (a.x + b.x) / 2;
      const midY = (a.y + b.y) / 2;
      const start = pinchRef.current;
      const nextScale = clampZoom(start.scale * (dist / start.dist));
      const k = nextScale / start.scale;
      setView({
        scale: nextScale,
        tx:
          k * start.tx +
          (1 - k) * (start.midX - start.cx) +
          (midX - start.midX),
        ty:
          k * start.ty +
          (1 - k) * (start.midY - start.cy) +
          (midY - start.midY),
      });
    } else if (pointersRef.current.size === 1 && dragRef.current) {
      const drag = dragRef.current;
      setView((current) => ({
        ...current,
        tx: drag.tx + (point.x - drag.startX),
        ty: drag.ty + (point.y - drag.startY),
      }));
    }
  }

  function handlePointerEnd(event: ReactPointerEvent<HTMLDivElement>) {
    pointersRef.current.delete(event.pointerId);
    if (pointersRef.current.size === 1) {
      const [point] = [...pointersRef.current.values()];
      dragRef.current = {
        startX: point.x,
        startY: point.y,
        tx: viewRef.current.tx,
        ty: viewRef.current.ty,
      };
      pinchRef.current = null;
    } else {
      dragRef.current = null;
      pinchRef.current = null;
    }
  }

  const title =
    media.kind === "image" ? media.alt || t("imagePreview") : t("diagramTitle");
  const contentTransform = `translate(-50%, -50%) translate(${view.tx}px, ${view.ty}px)`;

  return (
    <>
      <Dialog.Root open={open} onOpenChange={handleOpenChange}>
        <Dialog.Portal container={portalContainer ?? undefined}>
          <Dialog.Backdrop className="fixed inset-0 bg-kumo-recessed opacity-80 transition-all duration-150 data-ending-style:opacity-0 data-starting-style:opacity-0" />
          <Dialog.Popup className="fixed inset-[clamp(0.25rem,1vw,0.75rem)] flex flex-col overflow-hidden rounded-xl bg-kumo-base text-kumo-default shadow-m ring ring-kumo-line duration-150 transition-[scale,opacity] ease-[var(--default-transition-timing-function)] data-ending-style:scale-90 data-ending-style:opacity-0 data-starting-style:scale-90 data-starting-style:opacity-0">
            <div className="flex shrink-0 items-center gap-2 border-b border-kumo-line bg-kumo-base px-3 py-2">
              <Dialog.Title className="min-w-0 flex-1 truncate text-sm font-medium text-kumo-default">
                {title}
              </Dialog.Title>
              <Dialog.Description className="sr-only">
                {t("dialogHint")}
              </Dialog.Description>
              <div className="flex shrink-0 items-center gap-1">
                <Button
                  type="button"
                  variant="ghost"
                  shape="square"
                  size="base"
                  aria-label={t("zoomOut")}
                  title={t("zoomOut")}
                  icon={<MagnifyingGlassMinusIcon size={16} />}
                  disabled={view.scale <= MIN_ZOOM + 0.001}
                  onClick={() => zoomBy(1 / ZOOM_STEP)}
                />
                <span
                  className="hidden min-w-10 text-center text-sm tabular-nums text-kumo-subtle sm:inline"
                  aria-live="polite"
                >
                  {t("zoomPercent", { percent: Math.round(view.scale * 100) })}
                </span>
                <Button
                  type="button"
                  variant="ghost"
                  shape="square"
                  size="base"
                  aria-label={t("zoomIn")}
                  title={t("zoomIn")}
                  icon={<MagnifyingGlassPlusIcon size={16} />}
                  disabled={view.scale >= MAX_ZOOM - 0.001}
                  onClick={() => zoomBy(ZOOM_STEP)}
                />
                <Button
                  type="button"
                  variant="ghost"
                  shape="square"
                  size="base"
                  aria-label={t("resetZoom")}
                  title={t("resetZoom")}
                  icon={<ArrowsInIcon size={16} />}
                  onClick={() => setView({ scale: 1, tx: 0, ty: 0 })}
                />
                <Dialog.Close
                  render={(closeProps) => (
                    <Button
                      {...closeProps}
                      type="button"
                      variant="ghost"
                      shape="square"
                      size="base"
                      aria-label={t("close")}
                      title={t("close")}
                      icon={<XIcon size={18} />}
                    />
                  )}
                />
              </div>
            </div>
            <div
              ref={setViewportElement}
              className="relative min-h-0 flex-1 cursor-grab touch-none overflow-hidden bg-kumo-tint active:cursor-grabbing"
              onPointerDown={handlePointerDown}
              onPointerMove={handlePointerMove}
              onPointerUp={handlePointerEnd}
              onPointerCancel={handlePointerEnd}
              onDragStart={(event) => event.preventDefault()}
            >
              {media.kind === "diagram" ? (
                base ? (
                  <div
                    className="pointer-events-none absolute left-1/2 top-1/2 select-none [&_svg]:block [&_svg]:h-full [&_svg]:w-full"
                    style={{
                      width: base.width * view.scale,
                      height: base.height * view.scale,
                      transform: contentTransform,
                    }}
                    dangerouslySetInnerHTML={{ __html: dialogSvg }}
                  />
                ) : null
              ) : base ? (
                <img
                  src={media.src}
                  alt={media.alt ?? ""}
                  draggable={false}
                  onLoad={(event) => {
                    const image = event.currentTarget;
                    if (image.naturalWidth > 0 && image.naturalHeight > 0) {
                      setNatural({
                        src: currentSrc,
                        width: image.naturalWidth,
                        height: image.naturalHeight,
                      });
                    }
                  }}
                  className="pointer-events-none absolute left-1/2 top-1/2 max-w-none select-none"
                  style={{
                    width: base.width * view.scale,
                    height: base.height * view.scale,
                    transform: contentTransform,
                  }}
                />
              ) : (
                <img
                  src={media.src}
                  alt={media.alt ?? ""}
                  draggable={false}
                  onLoad={(event) => {
                    const image = event.currentTarget;
                    if (image.naturalWidth > 0 && image.naturalHeight > 0) {
                      setNatural({
                        src: currentSrc,
                        width: image.naturalWidth,
                        height: image.naturalHeight,
                      });
                    }
                  }}
                  className="pointer-events-none absolute left-1/2 top-1/2 max-h-[calc(100%-3rem)] max-w-[calc(100%-3rem)] -translate-x-1/2 -translate-y-1/2 select-none"
                />
              )}
            </div>
          </Dialog.Popup>
        </Dialog.Portal>
      </Dialog.Root>
      <span ref={anchorRef} aria-hidden />
    </>
  );
}
