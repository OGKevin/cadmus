"use client";

import { Button } from "@cloudflare/kumo/components/button";
import {
  CircleHalfIcon,
  PaletteIcon,
  PauseIcon,
  PlayIcon,
} from "@phosphor-icons/react";
import {
  useEffect,
  useReducer,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";
import { useTranslations } from "next-intl";
import { demoBooks } from "./library";
import { PressIndicator, useTour, type StepLabel } from "./tour";
import { KoboDevice, type BodyColour } from "./device";
import { CadmusScreen } from "./screen";
import "./device-demo.css";
import {
  createDemoReducer,
  initialDemoState,
  type DemoState,
  type Direction,
} from "./state";

const reducer = createDemoReducer(demoBooks);

function subscribeToTheme(onChange: () => void) {
  const observer = new MutationObserver(onChange);
  observer.observe(document.documentElement, {
    attributes: true,
    attributeFilter: ["data-mode"],
  });
  return () => observer.disconnect();
}

function useSiteTheme(): "light" | "dark" {
  return useSyncExternalStore(
    subscribeToTheme,
    () => (document.documentElement.dataset.mode === "dark" ? "dark" : "light"),
    () => "light",
  );
}

function usePrefersReducedMotion(): boolean | null {
  const [reduced, setReduced] = useState<boolean | null>(null);
  useEffect(() => {
    const media = window.matchMedia("(prefers-reduced-motion: reduce)");
    const update = () => setReduced(media.matches);
    update();
    media.addEventListener("change", update);
    return () => media.removeEventListener("change", update);
  }, []);
  return reduced;
}

export interface DeviceDemoProps {
  /** Follows the site theme until the visitor picks a colour when left out. */
  initialBody?: BodyColour;
  /** Follows the site theme until the visitor toggles inversion when left out. */
  initialInverted?: boolean;
  initialState?: Partial<DemoState>;
  autoplay?: boolean;
}

export function DeviceDemo({
  initialBody,
  initialInverted,
  initialState,
  autoplay = true,
}: DeviceDemoProps) {
  const t = useTranslations("deviceDemo");
  const [state, dispatch] = useReducer(reducer, {
    ...initialDemoState,
    ...initialState,
  });
  const theme = useSiteTheme();
  const [chosenBody, setChosenBody] = useState(initialBody);
  const [chosenInverted, setChosenInverted] = useState(initialInverted);
  const body: BodyColour = chosenBody ?? (theme === "dark" ? "black" : "white");
  const inverted = chosenInverted ?? theme === "dark";
  const otherBody = body === "black" ? "white" : "black";

  const [mode, setMode] = useState<"auto" | "play" | "paused">("auto");
  const [interacted, setInteracted] = useState(false);
  const reducedMotion = usePrefersReducedMotion();
  const demoRef = useRef<HTMLDivElement>(null);
  const deviceRef = useRef<HTMLDivElement>(null);
  const [visible, setVisible] = useState(false);

  useEffect(() => {
    const node = demoRef.current;
    if (!node) return;
    const observer = new IntersectionObserver(
      ([entry]) => {
        setVisible(entry.isIntersecting && entry.intersectionRatio >= 0.5);
      },
      { threshold: 0.5 },
    );
    observer.observe(node);
    return () => observer.disconnect();
  }, []);

  const playing =
    reducedMotion !== null &&
    visible &&
    !interacted &&
    (mode === "play" || (mode === "auto" && autoplay && !reducedMotion));

  const { cue, restart } = useTour(playing, dispatch);
  const stopAutoplay = () => setInteracted(true);

  const press = useRef<{ view: DemoState["view"]; handled: boolean } | null>(
    null,
  );

  const onPageButton = (
    direction: Direction,
    phase: "press" | "release" | "hold",
  ) => {
    if (phase === "press") {
      press.current = { view: state.view, handled: false };
      if (state.view === "home") dispatch({ type: "turn", direction });
      return;
    }
    const origin = press.current;
    if (phase === "release") press.current = null;
    if (!origin || origin.view !== state.view || state.view !== "reader") {
      return;
    }
    if (phase === "hold") {
      if (origin.handled) return;
      origin.handled = true;
      dispatch({ type: "chapter", direction });
      return;
    }
    if (!origin.handled) dispatch({ type: "turn", direction });
  };

  const autoPressed =
    cue && cue.phase === "press"
      ? cue.step.target === "next"
        ? 1
        : cue.step.target === "previous"
          ? -1
          : null
      : null;

  const stepLabels: Record<StepLabel, string> = {
    turn: t("steps.turn"),
    open: t("steps.open"),
    hold: t("steps.hold"),
    bars: t("steps.bars"),
    back: t("steps.back"),
  };

  const caption =
    playing && cue
      ? stepLabels[cue.step.label]
      : state.view === "home"
        ? t("homeHint")
        : t("readerHint");

  const captions = [
    t("homeHint"),
    t("readerHint"),
    ...Object.values(stepLabels),
  ];

  const onPlayToggle = () => {
    if (playing) {
      setMode("paused");
      return;
    }
    if (mode === "paused" && !interacted) {
      setMode("play");
      return;
    }
    dispatch({ type: "reset" });
    restart();
    setInteracted(false);
    setMode("play");
  };

  return (
    <div
      ref={demoRef}
      className="grid w-full gap-3 sm:grid-cols-[minmax(0,1fr)_auto]"
    >
      <div
        ref={deviceRef}
        className="relative"
        onPointerDown={stopAutoplay}
        onKeyDown={stopAutoplay}
        onClick={stopAutoplay}
        onFocus={stopAutoplay}
      >
        <KoboDevice
          body={chosenBody ?? "auto"}
          autoPressed={autoPressed}
          onPageButton={onPageButton}
        >
          <CadmusScreen
            books={demoBooks}
            state={state}
            dispatch={dispatch}
            inverted={chosenInverted ?? "auto"}
            announce={!playing}
          />
        </KoboDevice>
        {cue ? <PressIndicator cue={cue} device={deviceRef} /> : null}
      </div>
      <div className="flex justify-center gap-2 sm:flex-col sm:justify-start">
        <Button
          variant="secondary"
          shape="square"
          icon={playing ? <PauseIcon /> : <PlayIcon />}
          aria-label={playing ? t("pause") : t("play")}
          title={playing ? t("pause") : t("play")}
          onClick={onPlayToggle}
        />
        <Button
          variant="secondary"
          shape="square"
          icon={<PaletteIcon />}
          aria-label={
            otherBody === "black" ? t("switchToBlack") : t("switchToWhite")
          }
          title={
            otherBody === "black" ? t("switchToBlack") : t("switchToWhite")
          }
          onPointerDown={stopAutoplay}
          onClick={() => {
            stopAutoplay();
            setChosenBody(otherBody);
          }}
        />
        <Button
          variant="secondary"
          shape="square"
          icon={
            <span
              className="device-demo-invert-icon"
              data-inverted={chosenInverted ?? "auto"}
            >
              <CircleHalfIcon />
              <CircleHalfIcon weight="fill" />
            </span>
          }
          aria-label={t("invert")}
          aria-pressed={inverted}
          title={t("invert")}
          onPointerDown={stopAutoplay}
          onClick={() => {
            stopAutoplay();
            setChosenInverted(!inverted);
          }}
        />
      </div>
      <div className="grid gap-1 text-center text-[14px] text-kumo-subtle">
        <div className="grid">
          {captions.map((text, index) => (
            <p
              key={index}
              aria-hidden="true"
              className="invisible col-start-1 row-start-1"
            >
              {text}
            </p>
          ))}
          <p className="col-start-1 row-start-1">{caption}</p>
        </div>
        <p>{t("imitation")}</p>
      </div>
    </div>
  );
}
