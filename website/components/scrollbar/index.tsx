"use client";

import {
  type CSSProperties,
  type RefObject,
  useEffect,
  useRef,
  useState,
} from "react";
import "./scrollbar.css";

const EDGE_WIDTH = 24;
const HIDE_DELAY = 700;
const MIN_THUMB = 32;

const scrollbarOwners = new WeakMap<HTMLElement, number>();

function retainScrollbar(target: HTMLElement) {
  const owners = (scrollbarOwners.get(target) ?? 0) + 1;
  scrollbarOwners.set(target, owners);
  target.dataset.scrollbar = "custom";
}

function releaseScrollbar(target: HTMLElement) {
  const owners = (scrollbarOwners.get(target) ?? 1) - 1;
  if (owners > 0) {
    scrollbarOwners.set(target, owners);
    return;
  }
  scrollbarOwners.delete(target);
  delete target.dataset.scrollbar;
}

/** Drives the bar `root` for `target` until the returned function runs. */
function attachScrollbar(
  root: HTMLElement,
  target: HTMLElement,
  axis: "x" | "y",
  onVisible: (visible: boolean) => void,
): () => void {
  const page = target === document.documentElement;
  const events = page ? window : target;
  const vertical = axis === "y";
  let timer: number | undefined;
  let dragging = false;
  let nearEdge = false;
  let thumb = MIN_THUMB;
  retainScrollbar(target);

  const maxScroll = () =>
    Math.max(
      0,
      vertical
        ? target.scrollHeight - target.clientHeight
        : target.scrollWidth - target.clientWidth,
    );
  const trackLength = () => (vertical ? root.clientHeight : root.clientWidth);

  const measure = () => {
    const max = maxScroll();
    const track = trackLength();
    const shown = vertical
      ? target.clientHeight / target.scrollHeight
      : target.clientWidth / target.scrollWidth;
    const position = vertical ? target.scrollTop : target.scrollLeft;
    thumb = Math.max(MIN_THUMB, Math.min(track, shown * track));
    const offset = max > 0 ? (position / max) * (track - thumb) : 0;
    root.style.setProperty("--scrollbar-offset", `${offset}px`);
    root.style.setProperty("--scrollbar-length", `${thumb}px`);
    root.dataset.scrollable = max > 0 ? "true" : "false";
    return position;
  };
  let lastPosition = measure();

  const scheduleHide = () => {
    window.clearTimeout(timer);
    timer = window.setTimeout(() => {
      if (!dragging) onVisible(false);
    }, HIDE_DELAY);
  };
  const show = (autoHide = true) => {
    if (maxScroll() === 0) return;
    window.clearTimeout(timer);
    onVisible(true);
    if (autoHide) scheduleHide();
  };

  const scrollFromPointer = (event: PointerEvent) => {
    const box = root.getBoundingClientRect();
    const pointer = vertical
      ? event.clientY - box.top
      : event.clientX - box.left;
    const distance = Math.max(1, trackLength() - thumb);
    const ratio = Math.min(1, Math.max(0, (pointer - thumb / 2) / distance));
    if (vertical) target.scrollTop = ratio * maxScroll();
    else target.scrollLeft = ratio * maxScroll();
    measure();
  };

  const onScroll = () => {
    const position = measure();
    if (position === lastPosition) return;
    lastPosition = position;
    if (!nearEdge) show();
  };
  const onWindowPointerMove = (event: PointerEvent) => {
    if (event.pointerType === "touch" || dragging) return;
    const box = root.getBoundingClientRect();
    const { clientX: x, clientY: y } = event;
    const next = vertical
      ? x >= box.right - EDGE_WIDTH &&
        x <= box.right &&
        y >= box.top &&
        y <= box.bottom
      : y >= box.bottom - EDGE_WIDTH &&
        y <= box.bottom &&
        x >= box.left &&
        x <= box.right;
    if (next && !nearEdge) show(false);
    else if (!next && nearEdge) scheduleHide();
    nearEdge = next;
  };

  const onPointerDown = (event: PointerEvent) => {
    if (event.pointerType === "touch") return;
    event.preventDefault();
    dragging = true;
    show(false);
    root.setPointerCapture(event.pointerId);
    scrollFromPointer(event);
  };
  const onPointerMove = (event: PointerEvent) => {
    if (!dragging) return;
    event.preventDefault();
    scrollFromPointer(event);
  };
  const onPointerEnd = (event: PointerEvent) => {
    if (!dragging) return;
    dragging = false;
    nearEdge = false;
    if (root.hasPointerCapture(event.pointerId)) {
      root.releasePointerCapture(event.pointerId);
    }
    scheduleHide();
  };

  const observer = new ResizeObserver(() => measure());
  observer.observe(target);
  observer.observe(root);
  const observeContent = () => {
    const content = page ? [document.body] : target.children;
    for (const element of content) observer.observe(element);
  };
  observeContent();
  const mutations = new MutationObserver(observeContent);
  if (!page) mutations.observe(target, { childList: true });
  events.addEventListener("scroll", onScroll, { passive: true });
  window.addEventListener("pointermove", onWindowPointerMove, {
    passive: true,
  });
  root.addEventListener("pointerdown", onPointerDown);
  root.addEventListener("pointermove", onPointerMove);
  root.addEventListener("pointerup", onPointerEnd);
  root.addEventListener("pointercancel", onPointerEnd);

  return () => {
    window.clearTimeout(timer);
    releaseScrollbar(target);
    observer.disconnect();
    mutations.disconnect();
    events.removeEventListener("scroll", onScroll);
    window.removeEventListener("pointermove", onWindowPointerMove);
    root.removeEventListener("pointerdown", onPointerDown);
    root.removeEventListener("pointermove", onPointerMove);
    root.removeEventListener("pointerup", onPointerEnd);
    root.removeEventListener("pointercancel", onPointerEnd);
  };
}

/**
 * Scrollbar that hides until the user scrolls or points at the edge.
 *
 * Scrolls the page, or the element in `scroller`. An element's scrollbar must
 * be a sibling of that element inside a positioned parent.
 */
export function Scrollbar({
  scroller,
  axis = "y",
  start = 0,
  gutter = 0,
}: {
  scroller?: RefObject<HTMLElement | null>;
  axis?: "x" | "y";
  /** Pixels to leave free at the top, for example for a sticky header. */
  start?: number;
  /** Pixels the vertical bar sits outside the scroller's right edge. */
  gutter?: number;
}) {
  const rootRef = useRef<HTMLDivElement>(null);
  const [visible, setVisible] = useState(false);

  useEffect(() => {
    const root = rootRef.current;
    const target = scroller ? scroller.current : document.documentElement;
    if (!root || !target) return;
    return attachScrollbar(root, target, axis, setVisible);
  }, [scroller, axis]);

  return (
    <div
      ref={rootRef}
      className="scrollbar"
      data-axis={axis}
      data-page={scroller === undefined}
      data-visible={visible}
      style={
        {
          "--scrollbar-start": `${start}px`,
          "--scrollbar-gutter": `${gutter}px`,
        } as CSSProperties
      }
      aria-hidden="true"
    >
      <div className="scrollbar-thumb" />
    </div>
  );
}
