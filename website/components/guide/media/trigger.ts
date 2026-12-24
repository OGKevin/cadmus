"use client";

import {
  useRef,
  type KeyboardEvent as ReactKeyboardEvent,
  type MouseEvent as ReactMouseEvent,
  type PointerEvent as ReactPointerEvent,
} from "react";

const MEDIA_DRAG_THRESHOLD = 6;

export type MediaTriggerHandlers = {
  onPointerDown: (event: ReactPointerEvent<HTMLElement>) => void;
  onPointerMove: (event: ReactPointerEvent<HTMLElement>) => void;
  onPointerCancel: () => void;
  onClick: (event: ReactMouseEvent<HTMLElement>) => void;
  onKeyDown: (event: ReactKeyboardEvent<HTMLElement>) => void;
};

export function useMediaTrigger(onActivate: () => void): MediaTriggerHandlers {
  const startRef = useRef<{ x: number; y: number } | null>(null);
  const draggedRef = useRef(false);

  function moved(event: { clientX: number; clientY: number }) {
    const start = startRef.current;
    return start
      ? Math.hypot(event.clientX - start.x, event.clientY - start.y) >
          MEDIA_DRAG_THRESHOLD
      : false;
  }

  return {
    onPointerDown(event) {
      if (event.pointerType === "mouse" && event.button !== 0) {
        return;
      }
      startRef.current = { x: event.clientX, y: event.clientY };
      draggedRef.current = false;
    },
    onPointerMove(event) {
      if (moved(event)) {
        draggedRef.current = true;
      }
    },
    onPointerCancel() {
      startRef.current = null;
      draggedRef.current = false;
    },
    onClick(event) {
      const dragged = draggedRef.current || moved(event);
      startRef.current = null;
      draggedRef.current = false;
      if (dragged || event.currentTarget.closest("a")) {
        return;
      }
      onActivate();
    },
    onKeyDown(event) {
      if (
        event.key !== "Enter" &&
        event.key !== " " &&
        event.key !== "Spacebar"
      ) {
        return;
      }
      if (event.currentTarget.closest("a")) {
        return;
      }
      event.preventDefault();
      onActivate();
    },
  };
}
