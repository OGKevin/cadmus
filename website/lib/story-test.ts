import { expect, screen, userEvent, waitFor, within } from "storybook/test";

/**
 * Queries scoped to the open Kumo dialog, which portals outside the story
 * canvas. Waits until the dialog has begun to fade in, because nothing inside
 * it counts as visible before.
 */
export async function inDialog() {
  const dialog = await screen.findByRole("dialog");
  await waitFor(() => expect(dialog).toBeVisible());
  return within(dialog);
}

/** Replaces the text of an input the way a user would: clear, then type. */
export async function replaceText(input: HTMLElement, text: string) {
  await userEvent.clear(input);
  if (text) await userEvent.type(input, text);
}

/**
 * Leaves the page still for a screenshot: drops focus (no caret or focus ring)
 * and waits for running finite animations to finish.
 */
export async function settle() {
  if (document.activeElement instanceof HTMLElement) {
    document.activeElement.blur();
  }
  await Promise.all(
    document
      .getAnimations()
      .filter(
        (animation) =>
          animation.effect?.getComputedTiming().endTime !== Infinity,
      )
      .map((animation) => animation.finished.catch(() => undefined)),
  );
}
