
# Storybook tests

Website stories run as tests through
[`@storybook/addon-vitest`](https://storybook.js.org/docs/10/writing-tests/integrations/vitest-addon)
in Chromium and Firefox. Every story must render; a story with a `play` function also runs its
assertions.

## Running the tests

From `website/`:

```bash
bun run test-storybook           # smoke + interaction in Chromium, no visual
bun run test-storybook:firefox   # the same in Playwright's own Firefox
bun run test-storybook:docker    # everything, in the pinned Playwright container
bun run test-storybook:update    # rewrite visual baselines, in the same container
```

`test-storybook` falls back to a Chromium on `PATH` when Playwright's browser is not
available. Set `CHROMIUM_PATH` or `PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH` to choose one explicitly.

## Interaction tests

Put assertions in the story's `play` function. Use `fn()` spies in `args` and assert on them:

```tsx
import { expect, fn, userEvent, within } from "storybook/test";

const meta = { args: { onClose: fn() } };

export const Close: Story = {
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(canvas.getByRole("button", { name: "Close" }));
    await expect(args.onClose).toHaveBeenCalledOnce();
  },
};
```

## Visual tests

Opt a story or meta in with `tags: ["visual"]`. After `play`, the story is compared with its
baseline in `website/__screenshots__/`. Comparisons run only in the pinned container (and CI),
because pixels differ between hosts; update baselines there with `bun run test-storybook:update`.

Tag only stable layouts: fixed fixture data, no current time or year, no generated version, no
animations, no network. Dialogs and menus render outside the story root and are not captured.

On failure, the CI `storybook-test` job uploads the actual and diff images as the
`storybook-screenshots` artifact.
