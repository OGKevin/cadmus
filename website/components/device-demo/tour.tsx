"use client";

import { useEffect, useLayoutEffect, useRef, useState } from "react";
import type { RefObject } from "react";
import { demoBooks } from "./library";
import type { DemoAction } from "./state";

export type DemoTarget = "previous" | "next" | "book" | "middle" | "back";

export type StepLabel = "turn" | "open" | "hold" | "bars" | "back";

interface Step {
  target: DemoTarget;
  hold?: boolean;
  action: DemoAction;
  label: StepLabel;
}

type Phase = "aim" | "press" | "settle";

export interface Cue {
  step: Step;
  phase: Phase;
}

/** The book the tour opens; its row carries the `book` target. */
export const TOUR_BOOK_ID = demoBooks[0].id;

/** Starts and ends on the first shelf page, so the tour can repeat. */
const TOUR: readonly Step[] = [
  { target: "next", action: { type: "turn", direction: 1 }, label: "turn" },
  {
    target: "previous",
    action: { type: "turn", direction: -1 },
    label: "turn",
  },
  {
    target: "book",
    action: { type: "open", bookId: TOUR_BOOK_ID },
    label: "open",
  },
  { target: "next", action: { type: "turn", direction: 1 }, label: "turn" },
  {
    target: "next",
    hold: true,
    action: { type: "chapter", direction: 1 },
    label: "hold",
  },
  { target: "middle", action: { type: "toggleBars" }, label: "bars" },
  { target: "back", action: { type: "home" }, label: "back" },
];

const TAP_MS = 300;
const HOLD_MS = 900;

function phaseDuration({ step, phase }: Cue) {
  if (phase === "aim") return 1300;
  if (phase === "settle") return 1100;
  return step.hold ? HOLD_MS : TAP_MS;
}

/** Plays the tour while `running`; pausing keeps the place, `restart` goes back to the first step. */
export function useTour(
  running: boolean,
  dispatch: (action: DemoAction) => void,
) {
  const [position, setPosition] = useState<{ index: number; phase: Phase }>({
    index: 0,
    phase: "aim",
  });
  const cue: Cue = { step: TOUR[position.index], phase: position.phase };
  const duration = phaseDuration(cue);

  useEffect(() => {
    if (!running) return;
    const timer = window.setTimeout(() => {
      const { index, phase } = position;
      if (phase === "aim") {
        setPosition({ index, phase: "press" });
      } else if (phase === "press") {
        dispatch(TOUR[index].action);
        setPosition({ index, phase: "settle" });
      } else {
        setPosition({ index: (index + 1) % TOUR.length, phase: "aim" });
      }
    }, duration);
    return () => window.clearTimeout(timer);
  }, [running, position, duration, dispatch]);

  return {
    cue: running ? cue : null,
    restart: () => setPosition({ index: 0, phase: "aim" }),
  };
}

/** Finger mark over the control the tour is about to press; the ring fills while it presses. */
export function PressIndicator({
  cue,
  device,
}: {
  cue: Cue;
  device: RefObject<HTMLElement | null>;
}) {
  const mark = useRef<HTMLDivElement>(null);
  const { target, hold } = cue.step;
  const pressing = cue.phase === "press";

  useLayoutEffect(() => {
    if (cue.phase === "settle" || !mark.current || !device.current) return;
    const control = device.current.querySelector(`[data-demo="${target}"]`);
    if (!control) return;
    const outer = device.current.getBoundingClientRect();
    const box = control.getBoundingClientRect();
    const x = (box.left + box.width / 2 - outer.left) / outer.width;
    const y = (box.top + box.height / 2 - outer.top) / outer.height;
    mark.current.style.left = `${x * 100}%`;
    mark.current.style.top = `${y * 100}%`;
  }, [cue.phase, target, device]);

  return (
    <div
      ref={mark}
      aria-hidden="true"
      data-testid="press-indicator"
      className={`pointer-events-none absolute top-1/2 left-1/2 z-30 w-[11%] -translate-x-1/2 -translate-y-1/2 transition-[left,top,opacity] duration-500 ease-out motion-reduce:transition-none ${
        cue.phase === "settle" ? "opacity-0" : "opacity-100"
      }`}
    >
      <svg viewBox="0 0 40 40" className="block w-full">
        <circle
          cx="20"
          cy="20"
          r="12"
          fill="#2563eb"
          fillOpacity={pressing ? 0.85 : 0.45}
          stroke="#fff"
          strokeWidth="1.5"
          className="origin-center transition-transform duration-150 motion-reduce:transition-none"
          style={{ transform: pressing ? "scale(0.8)" : "scale(1)" }}
        />
        <circle
          cx="20"
          cy="20"
          r="17"
          fill="none"
          stroke="#2563eb"
          strokeWidth="3"
          pathLength={1}
          strokeDasharray="1 1"
          strokeDashoffset={pressing ? 0 : 1}
          opacity={pressing ? 1 : 0}
          transform="rotate(-90 20 20)"
          style={{
            transition: pressing
              ? `stroke-dashoffset ${hold ? HOLD_MS : TAP_MS}ms linear`
              : "none",
          }}
        />
      </svg>
    </div>
  );
}
