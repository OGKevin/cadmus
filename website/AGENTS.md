<!-- BEGIN:nextjs-agent-rules -->

## This is NOT the Next.js you know

This version has breaking changes — APIs, conventions, and file structure may all differ from your training data. Read the relevant guide in `node_modules/next/dist/docs/` (resolved from this file's directory; in monorepos the `next` package may not be visible from the repo root) before writing any code. Heed deprecation notices.

This block is written and re-added by `next dev` — verify at `node_modules/next/dist/server/lib/generate-agent-files.js`. Removing it from a diff only re-creates the uncommitted change; committing it with your work keeps the tree clean.

<!-- END:nextjs-agent-rules -->

## Reuse

Reuse as much as possible. Before writing a component, hook, helper or style, look for one in this order:

1. Kumo.
2. `components/` and `lib/`, including the parts of other sections such as the guide.
3. A package that is already in `package.json`.

- When something almost fits, extend it and use that one everywhere. Move it out of its section
  (`Generic/` in Storybook) and switch its existing callers in the same change.
- Do not write a second version of something the site already has, and do not copy its styles or
  behavior. When Kumo and an existing component both cover a need, keep the one that can serve every
  caller.
- When nothing can be reused, say in the design or the PR what you looked at and why it did not fit.

## Kumo

- Load the `kumo-design` skill before designing or reviewing UI. It is not committed: devenv
  installs it from the upstream `cloudflare/kumo` repo into `.agents/skills/kumo-design/` at the
  tag matching `kumoVersion` in `devenv.nix` (task `kumo-skill:install`), so it only exists after
  entering the devenv shell.
- Component API and tokens come from the installed package, so they always match the version in
  `bun.lock`: read `node_modules/@cloudflare/kumo/ai/USAGE.md` first. Look props up in
  `node_modules/@cloudflare/kumo/ai/component-registry.md` (or `.json`) per component with grep;
  both files are far too large to read whole.
- `USAGE.md` and the registry can lag the skill. Where they disagree, the skill wins.

## Fumadocs

- Load the `fumadocs` skill before changing the API explorer. It is not committed: devenv
  installs it from the upstream `fuma-nama/fumadocs` repo into `.agents/skills/fumadocs/` at
  the tag matching `fumadocsVersion` in `devenv.nix` (task `fumadocs-skill:install`), so it
  only exists after entering the devenv shell.
- Fumadocs serves the API explorer (`app/(explorer)/[locale]/` and
  `components/api-explorer/`) and the guide (`app/[locale]/guide/` and
  `components/guide/`). The guide is built from plain Markdown under `docs/src`
  by the build-time loader in `website/lib/guide/`; `fumadocs-mdx` is not
  installed.
- Installed types under `node_modules/fumadocs-*` win over online docs and examples when they
  disagree.
- Production builds use `output: "export"`, so a search route must be static or client-side;
  dynamic server routes do not work. Search uses the static index at
  `/_shared/docs-search.json`.
- Kumo-styled UI also needs the `kumo-design` skill.

## Storybook stories

Stories live next to the component as `website/components/<name>/index.stories.tsx`. Storybook
collects `website/components/**/*.stories.@(ts|tsx)` (`.storybook/main.ts`); `.storybook/preview.tsx`
provides the theme, `next-intl` and the page chrome (`parameters.pageChrome`). A story is how a
reviewer sees and tries a component, so it must be rich and interactive, not a static picture.

### Shape

- CSF3: `Meta<typeof Component>` plus `StoryObj`. `title` places the story in the sidebar by the
  section of the site that uses it (sorted in `.storybook/preview.tsx`):
  - `Generic/<Name>`: building blocks any section may use (`Panel`, `ChoiceSelect`).
  - `Site/<Name>`: chrome shared by the public site (`Header`, `Footer`, `NotFound`).
  - `Home/<Name>`: the landing page and its parts.
  - `Companion/<Area>/<Name>` for a Companion page and its parts, for example `Companion/Logs/Page`
    or `Companion/OTA/BuildStatus`; shell parts shared by all Companion pages sit directly under
    `Companion/` or `Companion/Connection/`.
  - `ApiExplorer/<Name>` for the API explorer.

  A whole page or a page-level component is `Page` in its section. Move a component to `Generic/`
  once a second section uses it.
- One story per meaningful state, named for the state (`SignedOut`, `Loading`, `ConfirmDelete`,
  `Done`). Every state is a URL a reviewer can open; do not hide states behind controls only.
- Include the edge cases in the fixtures: empty, long text, error, in-progress, expired, and
  whatever else the component branches on.
- Fixtures are typed constants in the story file. No network calls: a page that needs an API takes
  an `api` prop and the story passes a fake built by a small `apiWith(overrides)` helper.
- A multi-step flow takes `initial*` props (`initialStep`, `initialTarget`, `initialLayout`) so
  that a story can start at any step. The component still owns the live state.
- Text comes from `next-intl` messages.
- Props that exist only to inspect the component (a viewport `frame`) belong to the story `args`,
  not to the component.

### Phone and desktop

Every page-level story has a `frame` arg, default `desktop`. A decorator draws the frame, so the
reviewer flips between phone and desktop with the Storybook controls instead of resizing the
window:

```tsx
type Frame = "phone" | "desktop";
type Args = ComponentProps<typeof Page> & { frame: Frame };

const withFrame: Decorator = (Story, context) =>
  context.args.frame === "desktop" ? (
    <div className="mx-auto max-w-[1280px] overflow-hidden rounded-xl border border-kumo-line">
      <div className="flex items-center gap-2 border-b border-kumo-line bg-kumo-tint px-4 py-2">
        <span className="size-3 rounded-full bg-kumo-fill" />
        <span className="size-3 rounded-full bg-kumo-fill" />
        <span className="size-3 rounded-full bg-kumo-fill" />
        <span className="ml-3 flex-1 rounded-md bg-kumo-base px-3 py-1 text-xs text-kumo-subtle">
          http://cadmus.local/en/companion/
        </span>
      </div>
      <div className="p-8">
        <Story />
      </div>
    </div>
  ) : (
    <div className="mx-auto max-w-[400px] rounded-[2.5rem] border-8 border-kumo-fill p-4">
      <Story />
    </div>
  );

const meta: Meta<Args> = {
  title: "Companion/Example/Page",
  component: Page,
  decorators: [withFrame],
  // The key remounts the page when the frame or layout changes, so its state restarts from the args.
  render: ({ frame, ...props }) => (
    <Page key={`${frame}-${props.layout}`} {...props} />
  ),
  args: { frame: "desktop" /* , fixtures */ },
  argTypes: {
    frame: { control: "inline-radio", options: ["phone", "desktop"] },
    layout: {
      control: "inline-radio",
      options: ["auto", "cards", "compact"],
      mapping: { auto: undefined },
    },
  },
};
export default meta;
type Story = StoryObj<Args>;

const phone = { frame: "phone" } as const;

export const List: Story = {};
export const PhoneList: Story = { args: phone };
export const PhoneListCards: Story = { args: { ...phone, layout: "cards" } };
```

- Give each layout-relevant state a `Phone*` story as well, so it has a direct link. A story that
  exists only for a phone-sized screen sets `frame: "phone"` in its own `args`.
- Layouts that react to the window (the guide frame and API explorer) use the viewport global for
  phone stories instead of the frame decorator.
- A page that adapts to its width measures its own root with a `ResizeObserver` (for example
  compact rows below 768 px, cards above) and offers an in-page toggle for the reviewer to override
  it. Keep that separate from the story's `frame`: the frame only sets the available width.

### Interactive

A reviewer must be able to click through the whole workflow.

- Keep every user-changeable thing in local `useState`: toggles, "load more", search or lookup
  fields, dialogs, confirmations, the final screen.
- A step that needs something a story cannot do (an external sign-in approval, the device doing
  work) gets a visible stand-in that triggers the next transition, for example a small underlined
  `(story) simulate approval` button. Label it so nobody mistakes it for shipped UI.
- Use `userEvent`/`within` from `storybook/test` in a `play` function to put a story into a state
  that is awkward to reach with props, for example an open dropdown, and to assert the outcome
  (see "Testing stories"). Shared helpers (`inDialog`, `replaceText`, `settle`) live in
  `lib/story-test.ts`.

### Testing stories

Storybook tests run through `@storybook/addon-vitest` (Vitest browser mode with Chromium). Every
story is a smoke test that must render without error; stories with a `play` function also run it
and check its assertions. The existing `bun run test` script is unrelated (Bun unit tests).

Add assertions inside `play` with `expect`, `within`, `userEvent`, `waitFor` and `fn` from
`storybook/test`. Create handler spies with `fn()` in `args` and assert on them in `play`:

```tsx
import { expect, fn, userEvent } from "storybook/test";

const meta = { args: { onSave: fn() } };

export const Save: Story = {
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(canvas.getByRole("button", { name: "Save" }));
    await expect(args.onSave).toHaveBeenCalledOnce();
  },
};
```

Run the smoke and interaction tests natively (no screenshots):

```bash
cd website
bun run test-storybook
```

When Playwright's own Chromium is not installed, the config uses one found on `PATH`, or
`CHROMIUM_PATH` / `PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH` when set.

CI and `test-storybook:docker` also run every story in Firefox;
`bun run test-storybook:firefox` needs Playwright's own Firefox.

Visual comparisons run only in the pinned Playwright container (`mcr.microsoft.com/playwright` at
the `playwright` version in `bun.lock`), because pixel output differs between hosts. Opt a story in by
adding the `visual` tag to its meta or story (`tags: ["visual"]`). After render and `play`, the
story root is compared with the committed baseline at
`website/__screenshots__/<story-id>.png`. Visual checks are skipped in native runs. Run
everything, including visual comparisons:

```bash
cd website
bun run test-storybook:docker
```

Rewrite baselines in the same container, only when the visual change is intentional:

```bash
cd website
bun run test-storybook:update
```

Commit the changed PNGs in `website/__screenshots__/`.

Only tag stable layouts as `visual`: fixed fixture data, no live time (`new Date()`/current year),
no generated version (`LATEST_VERSION` differs in a shallow checkout), no animations or
transitions that change after `play`, no network requests (maps, lookups), no random values.
Dialogs and menus render outside the story root and are not captured.

Avoid excluding stories from the suite. If a story genuinely cannot run, mark it
`tags: ["!test"]` and explain why in the PR.

### Run it and look at it

Run from `website/`. `next.config.ts` refuses to load without `COMPANION_PROXY_ORIGIN` unless the
process is `bun run dev`, so give Storybook a dummy one:

```bash
COMPANION_PROXY_ORIGIN=http://127.0.0.1:1 bun run storybook -- --ci --no-open
```

It listens on port 6006. Open each story in a real browser through its iframe URL,
`http://localhost:6006/iframe.html?viewMode=story&id=<title>--<story>` (both lowercase kebab, for
example `companion-example-page--desktop-list`), screenshot it, and fix what looks wrong. Check the
phone frame and a 1440x1000 desktop viewport, every state the reviewer will see, not just one.

Before handing over, from `website/`:

```bash
bun run format:fix
bun run lint
bun run typecheck 2>&1 | grep <name>   # expect no output
```

The full type check may report errors in unrelated files. Only errors in the changed directory count.

<!-- BEGIN:nextjs-agent-upgrade -->

## Next.js upgrade reminders

Upgrade reminders emitted by this project's installed Next.js CLI during `next dev` or `next build` are part of the `experimental.agentUpgrade` workflow. Follow these reminders' instructions while respecting user instructions declining upgrades.

<!-- END:nextjs-agent-upgrade -->
