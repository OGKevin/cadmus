import { afterEach, beforeEach, expect } from "vitest";

declare const __STORYBOOK_VISUAL__: boolean;

interface StoryTestContext {
  story?: {
    id: string;
    tags?: string[];
  };
}

let bodyChildrenBefore = new Set<Element>();

beforeEach(() => {
  bodyChildrenBefore = new Set(document.body.children);
});

/**
 * Stories tagged `visual` get a screenshot comparison after their play
 * function, but only when STORYBOOK_VISUAL=1 (the container scripts set it).
 * `composeStory` renders the story into a new div appended to document.body;
 * that div is the story root. Baselines live at
 * `website/__screenshots__/<sanitized-story-id>.png` (see `vitest.config.ts`).
 */
afterEach(async (context) => {
  if (!__STORYBOOK_VISUAL__) return;
  const story = (context as StoryTestContext).story;
  if (!story?.tags?.includes("visual")) return;
  if (context.task.result?.state === "fail") return;
  const root = [...document.body.children].find(
    (child) => !bodyChildrenBefore.has(child),
  ) as HTMLElement | undefined;
  if (!root) {
    throw new Error(`Visual story ${story.id} did not render a story root`);
  }
  await document.fonts.ready;
  await expect.element(root).toMatchScreenshot(story.id);
});
