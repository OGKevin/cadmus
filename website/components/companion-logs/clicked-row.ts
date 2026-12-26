import type { MouseEvent } from "react";

/** Whether a click landed on the row itself, not on a control or a selection. */
export function clickedRow(event: MouseEvent<HTMLElement>): boolean {
  const { target, currentTarget } = event;
  return (
    target instanceof Element &&
    currentTarget.contains(target) &&
    !target.closest(
      "button, a, input, label, [role=checkbox], [data-log-details]",
    ) &&
    (window.getSelection()?.isCollapsed ?? true)
  );
}
