"use client";

import { useEffect, useRef, useState } from "react";

const EDGE_WIDTH = 24;
const HIDE_DELAY = 700;

export function GuideScrollbar() {
  const rootRef = useRef<HTMLDivElement>(null);
  const timerRef = useRef<number | undefined>(undefined);
  const draggingRef = useRef(false);
  const [visible, setVisible] = useState(false);

  useEffect(() => {
    const root = rootRef.current;
    if (!root) return;
    document.documentElement.dataset.guideScrollbar = "mounted";

    const maxScroll = () =>
      Math.max(0, document.documentElement.scrollHeight - window.innerHeight);

    const measure = () => {
      const max = maxScroll();
      const track = window.innerHeight;
      const thumb = Math.max(
        32,
        Math.min(
          track,
          (track / document.documentElement.scrollHeight) * track,
        ),
      );
      const top = max > 0 ? (window.scrollY / max) * (track - thumb) : 0;
      root.style.setProperty("--guide-scroll-top", `${top}px`);
      root.style.setProperty("--guide-scroll-height", `${thumb}px`);
      root.dataset.scrollable = max > 0 ? "true" : "false";
    };

    const clearHide = () => {
      if (timerRef.current !== undefined) {
        window.clearTimeout(timerRef.current);
        timerRef.current = undefined;
      }
    };

    const scheduleHide = () => {
      clearHide();
      timerRef.current = window.setTimeout(() => {
        if (!draggingRef.current) setVisible(false);
      }, HIDE_DELAY);
    };

    const show = (autoHide = true) => {
      if (maxScroll() === 0) return;
      clearHide();
      setVisible(true);
      if (autoHide) scheduleHide();
    };

    const scrollFromPointer = (event: PointerEvent) => {
      const max = maxScroll();
      if (max === 0) return;
      const height =
        Number.parseFloat(
          root.style.getPropertyValue("--guide-scroll-height"),
        ) || 32;
      const distance = Math.max(1, window.innerHeight - height);
      const ratio = Math.min(
        1,
        Math.max(0, (event.clientY - height / 2) / distance),
      );
      window.scrollTo(0, ratio * max);
      measure();
    };

    const onScroll = () => {
      measure();
      show();
    };
    const onResize = () => measure();
    let nearEdge = false;

    const onWindowPointerMove = (event: PointerEvent) => {
      if (event.pointerType === "touch" || draggingRef.current) return;
      const nextNearEdge = event.clientX >= window.innerWidth - EDGE_WIDTH;
      if (nextNearEdge && !nearEdge) show(false);
      else if (!nextNearEdge && nearEdge) scheduleHide();
      nearEdge = nextNearEdge;
    };

    const onPointerDown = (event: PointerEvent) => {
      if (event.pointerType === "touch") return;
      event.preventDefault();
      draggingRef.current = true;
      clearHide();
      setVisible(true);
      root.setPointerCapture(event.pointerId);
      scrollFromPointer(event);
    };
    const onPointerMove = (event: PointerEvent) => {
      if (draggingRef.current) {
        event.preventDefault();
        scrollFromPointer(event);
      }
    };
    const onPointerEnd = (event: PointerEvent) => {
      if (!draggingRef.current) return;
      draggingRef.current = false;
      if (root.hasPointerCapture(event.pointerId)) {
        root.releasePointerCapture(event.pointerId);
      }
      scheduleHide();
    };

    const observer = new ResizeObserver(measure);
    observer.observe(document.body);
    window.addEventListener("scroll", onScroll, { passive: true });
    window.addEventListener("resize", onResize);
    window.addEventListener("pointermove", onWindowPointerMove, {
      passive: true,
    });
    root.addEventListener("pointerdown", onPointerDown);
    root.addEventListener("pointermove", onPointerMove);
    root.addEventListener("pointerup", onPointerEnd);
    root.addEventListener("pointercancel", onPointerEnd);
    measure();

    return () => {
      clearHide();
      delete document.documentElement.dataset.guideScrollbar;
      observer.disconnect();
      window.removeEventListener("scroll", onScroll);
      window.removeEventListener("resize", onResize);
      window.removeEventListener("pointermove", onWindowPointerMove);
      root.removeEventListener("pointerdown", onPointerDown);
      root.removeEventListener("pointermove", onPointerMove);
      root.removeEventListener("pointerup", onPointerEnd);
      root.removeEventListener("pointercancel", onPointerEnd);
    };
  }, []);

  return (
    <div
      ref={rootRef}
      className="guide-scrollbar"
      data-visible={visible}
      aria-hidden="true"
    >
      <div className="guide-scrollbar-thumb" />
    </div>
  );
}
