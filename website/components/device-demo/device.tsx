"use client";

import { useEffect, useRef, useState } from "react";
import type {
  KeyboardEvent as ReactKeyboardEvent,
  MouseEvent as ReactMouseEvent,
  PointerEvent as ReactPointerEvent,
  ReactNode,
} from "react";
import { useTranslations } from "next-intl";
import type { Direction } from "./state";

export type BodyColour = "black" | "white";

type PageButtonPhase = "press" | "release" | "hold";

const HOLD_DELAY_MS = 666;

/**
 * Positions and sizes on the drawn e-reader, measured from its top left corner. `cqw` is 1% of the
 * e-reader's width, so the drawing keeps its proportions at any size. The drawing is 1446 by 1610
 * units of 0.1 mm, so a value is `units / 14.46`: the screen is 1070 by 1422 units.
 */
const SCREEN_LEFT = "6.2241cqw";
const SCREEN_TOP = "6.5007cqw";
const SCREEN_WIDTH = "73.9972cqw";
const SCREEN_HEIGHT = "98.3402cqw";

/**
 * The area that reacts to a press on a page-turn button. It is wider than the visible button, so a
 * finger can hit it on a phone. Both buttons share the left edge, width and height.
 */
const HIT_LEFT = "82.1107cqw";
const HIT_WIDTH = "16cqw";
const HIT_HEIGHT = "16.5975cqw";
const TOP_BUTTON_TOP = "37.3444cqw";
const BOTTOM_BUTTON_TOP = "57.3997cqw";

interface PressSession {
  source: "pointer" | "key";
  pointerId: number | null;
  held: boolean;
}

interface PageButtonProps {
  direction: Direction;
  label: string;
  top: string;
  /** Shows the button as pressed while the demo plays by itself. */
  autoPressed: boolean;
  onPageButton: (direction: Direction, phase: PageButtonPhase) => void;
}

/**
 * Capture keeps a drag off the button inside the same press. Synthetic events (tests, assistive
 * technology) have no active pointer, so the browser throws; the press still counts without capture.
 */
function capturePointer(element: HTMLElement, pointerId: number) {
  try {
    element.setPointerCapture(pointerId);
  } catch (error) {
    if (!(error instanceof DOMException && error.name === "NotFoundError")) {
      throw error;
    }
  }
}

function PageButton({
  direction,
  label,
  top,
  autoPressed,
  onPageButton,
}: PageButtonProps) {
  const [userPressed, setPressed] = useState(false);
  const pressed = userPressed || autoPressed;
  const sessionRef = useRef<PressSession | null>(null);
  const holdTimerRef = useRef<number | null>(null);
  const suppressClickRef = useRef(false);
  const clickClearTimerRef = useRef<number | null>(null);

  useEffect(() => {
    return () => {
      window.clearTimeout(holdTimerRef.current ?? undefined);
      window.clearTimeout(clickClearTimerRef.current ?? undefined);
    };
  }, []);

  function clearHoldTimer() {
    if (holdTimerRef.current !== null) {
      window.clearTimeout(holdTimerRef.current);
      holdTimerRef.current = null;
    }
  }

  function clearClickSuppression() {
    if (clickClearTimerRef.current !== null) {
      window.clearTimeout(clickClearTimerRef.current);
      clickClearTimerRef.current = null;
    }
    suppressClickRef.current = false;
  }

  function scheduleClickSuppressionClear() {
    if (clickClearTimerRef.current !== null) {
      window.clearTimeout(clickClearTimerRef.current);
    }
    clickClearTimerRef.current = window.setTimeout(() => {
      clickClearTimerRef.current = null;
      suppressClickRef.current = false;
    }, 0);
  }

  function startPress(source: "pointer" | "key", pointerId: number | null) {
    if (sessionRef.current !== null) return;
    clearClickSuppression();
    suppressClickRef.current = true;
    sessionRef.current = { source, pointerId, held: false };
    setPressed(true);
    onPageButton(direction, "press");
    holdTimerRef.current = window.setTimeout(() => {
      holdTimerRef.current = null;
      const session = sessionRef.current;
      if (session === null) return;
      session.held = true;
      onPageButton(direction, "hold");
    }, HOLD_DELAY_MS);
  }

  function endPress(callRelease: boolean) {
    clearHoldTimer();
    const session = sessionRef.current;
    sessionRef.current = null;
    setPressed(false);
    if (callRelease && session !== null && !session.held) {
      onPageButton(direction, "release");
    }
  }

  function handlePointerDown(event: ReactPointerEvent<HTMLButtonElement>) {
    if (event.button !== 0 || !event.isPrimary) return;
    capturePointer(event.currentTarget, event.pointerId);
    startPress("pointer", event.pointerId);
  }

  function handleMissingPointerSession(
    event: ReactPointerEvent<HTMLButtonElement>,
    clearNow: boolean,
  ) {
    if (!event.isPrimary || !suppressClickRef.current) return;
    if (clearNow) {
      clearClickSuppression();
    } else {
      scheduleClickSuppressionClear();
    }
  }

  function handlePointerUp(event: ReactPointerEvent<HTMLButtonElement>) {
    const session = sessionRef.current;
    if (session === null) {
      handleMissingPointerSession(event, false);
      return;
    }
    if (session.source !== "pointer" || session.pointerId !== event.pointerId) {
      return;
    }
    endPress(true);
    if (event.currentTarget.hasPointerCapture(event.pointerId)) {
      event.currentTarget.releasePointerCapture(event.pointerId);
    }
    scheduleClickSuppressionClear();
  }

  function handlePointerCancel(event: ReactPointerEvent<HTMLButtonElement>) {
    const session = sessionRef.current;
    if (session === null) {
      handleMissingPointerSession(event, true);
      return;
    }
    if (session.source !== "pointer" || session.pointerId !== event.pointerId) {
      return;
    }
    endPress(false);
    clearClickSuppression();
  }

  function handleLostPointerCapture(
    event: ReactPointerEvent<HTMLButtonElement>,
  ) {
    const session = sessionRef.current;
    if (session === null) {
      handleMissingPointerSession(event, false);
      return;
    }
    if (session.source !== "pointer" || session.pointerId !== event.pointerId) {
      return;
    }
    endPress(false);
    clearClickSuppression();
  }

  function handleKeyDown(event: ReactKeyboardEvent<HTMLButtonElement>) {
    if (event.key !== "Enter" && event.key !== " " && event.key !== "Spacebar")
      return;
    event.preventDefault();
    if (event.repeat) return;
    startPress("key", null);
  }

  function handleKeyUp(event: ReactKeyboardEvent<HTMLButtonElement>) {
    if (event.key !== "Enter" && event.key !== " " && event.key !== "Spacebar")
      return;
    event.preventDefault();
    if (sessionRef.current?.source !== "key") return;
    endPress(true);
    scheduleClickSuppressionClear();
  }

  function handleClick(event: ReactMouseEvent<HTMLButtonElement>) {
    if (sessionRef.current !== null) return;
    if (suppressClickRef.current) {
      clearClickSuppression();
      return;
    }
    event.preventDefault();
    onPageButton(direction, "press");
    onPageButton(direction, "release");
  }

  function handleBlur() {
    const source = sessionRef.current?.source;
    endPress(false);
    if (source === "key") {
      clearClickSuppression();
    }
  }

  const pillTone = pressed
    ? "bg-(--demo-pill-pressed)"
    : "bg-(--demo-pill) group-hover:bg-(--demo-pill-hover)";

  return (
    <button
      type="button"
      data-demo={direction === 1 ? "next" : "previous"}
      aria-label={label}
      onPointerDown={handlePointerDown}
      onPointerUp={handlePointerUp}
      onPointerCancel={handlePointerCancel}
      onLostPointerCapture={handleLostPointerCapture}
      onKeyDown={handleKeyDown}
      onKeyUp={handleKeyUp}
      onClick={handleClick}
      onBlur={handleBlur}
      onContextMenu={(event) => event.preventDefault()}
      className="group absolute z-10 flex cursor-pointer touch-manipulation appearance-none select-none items-center justify-center rounded-full border-0 bg-transparent p-0 focus:outline-none"
      style={{ left: HIT_LEFT, top, width: HIT_WIDTH, height: HIT_HEIGHT }}
    >
      <span
        aria-hidden="true"
        className={`pointer-events-none block rounded-full motion-safe:transition-all motion-safe:duration-[80ms] motion-safe:ease-out group-focus-visible:outline-solid group-focus-visible:outline-[0.34cqw] group-focus-visible:outline-offset-[0.34cqw] group-focus-visible:outline-[#3b82f6] ${
          pressed
            ? "-translate-x-[0.26cqw] scale-y-[0.97]"
            : "translate-x-0 scale-y-100"
        } ${pillTone}`}
        style={{
          width: "4.1494cqw",
          height: "100%",
          boxShadow: "var(--demo-pill-shadow)",
        }}
      />
    </button>
  );
}

export function KoboDevice({
  body,
  autoPressed = null,
  onPageButton,
  children,
}: {
  /** "auto" follows the site theme. */
  body: BodyColour | "auto";
  autoPressed?: Direction | null;
  onPageButton: (
    direction: Direction,
    phase: "press" | "release" | "hold",
  ) => void;
  children: ReactNode;
}) {
  const t = useTranslations("deviceDemo");

  return (
    <div
      role="group"
      aria-label={t("device")}
      data-device-body={body}
      className="device-demo-body relative w-full"
      style={{ aspectRatio: "1446 / 1610", containerType: "inline-size" }}
    >
      <div
        className="absolute inset-0 overflow-hidden"
        style={{
          borderRadius: "5.53cqw",
          background: "var(--demo-surface)",
          boxShadow: "var(--demo-shadow)",
        }}
      >
        <div
          aria-hidden="true"
          className="pointer-events-none absolute"
          style={{
            left: "80.1cqw",
            top: 0,
            bottom: 0,
            width: "3.2cqw",
            background: "var(--demo-grip)",
          }}
        />

        <div
          className="absolute"
          style={{
            left: SCREEN_LEFT,
            top: SCREEN_TOP,
            width: SCREEN_WIDTH,
            height: SCREEN_HEIGHT,
          }}
        >
          <div
            className="relative h-full w-full overflow-hidden"
            style={{
              containerType: "size",
              backgroundColor: "#f4f4f0",
              borderRadius: "0.7cqw",
              boxShadow:
                "inset 0 0.4cqw 0.95cqw rgba(0,0,0,0.3), inset 0 0 0 0.1cqw rgba(0,0,0,0.16)",
            }}
          >
            {children}
          </div>
        </div>

        <div
          aria-hidden="true"
          className="pointer-events-none absolute flex items-center justify-center select-none"
          style={{
            left: 0,
            right: 0,
            top: "104.8409cqw",
            height: "6.5007cqw",
            color: "var(--demo-mark)",
            fontSize: "2.7cqw",
            fontWeight: 600,
            letterSpacing: "0.06em",
            lineHeight: 1,
          }}
        >
          cadmus
        </div>

        <PageButton
          direction={-1}
          label={t("previousPage")}
          top={TOP_BUTTON_TOP}
          autoPressed={autoPressed === -1}
          onPageButton={onPageButton}
        />
        <PageButton
          direction={1}
          label={t("nextPage")}
          top={BOTTOM_BUTTON_TOP}
          autoPressed={autoPressed === 1}
          onPageButton={onPageButton}
        />
      </div>
    </div>
  );
}
