import { LOG_HEADER_HEIGHT } from "./use-virtual-lines";

const MIN_THUMB = 24;

/**
 * Shows where the visible lines are in the whole log. A normal scrollbar only
 * knows the loaded lines, so its thumb would move with every page load.
 *
 * It only shows the place and takes no input. `before` and `after` are the
 * bytes of the log above and below the visible lines.
 */
export function LogPosition({
  before,
  after,
  size,
}: {
  before: number;
  after: number;
  size: number;
}) {
  const hidden = before + after;
  if (size <= 0 || hidden <= 0) return null;
  const shown = Math.max(0, 1 - hidden / size) * 100;
  const height = `max(${shown}%, ${MIN_THUMB}px)`;
  return (
    <div
      aria-hidden
      data-log-position
      className="pointer-events-none absolute right-0.5 bottom-0 z-30 w-1.5"
      style={{ top: LOG_HEADER_HEIGHT }}
    >
      <div
        className="absolute w-full rounded-full bg-(--text-color-kumo-subtle) opacity-60"
        style={{
          height,
          top: `calc((100% - ${height}) * ${before / hidden})`,
        }}
      />
    </div>
  );
}
