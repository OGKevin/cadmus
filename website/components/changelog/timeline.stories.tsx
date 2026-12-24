import type { Decorator, Meta, StoryObj } from "@storybook/nextjs-vite";
import { expect, userEvent, within } from "storybook/test";
import { changelogForClient } from "@/lib/changelog/data";
import { parseChangelog } from "@/lib/changelog/parse.ts";
import { ChangelogTimeline } from "./timeline";

const data = changelogForClient(
  parseChangelog(`## [1.0.0](https://example.com/compare/v0.9.0...v1.0.0) (2026-01-01)

### ⚠ BREAKING CHANGES

- **ui:** The menu moved.

### Features

- first change
- second change
- third change
- fourth change
- fifth change
- sixth change
- seventh change
- eighth change
- ninth change

## Cadmus Fork

This project is now maintained as **Cadmus**, a fork of the [Plato](https://example.com/plato) document reader.

## [0.9.0](https://example.com/compare/v0.8.0...v0.9.0) (2025-01-01)

### Bug Fixes

- **fix:** A fix.
`),
);

const withFrame: Decorator = (Story, context) =>
  context.args.frame === "desktop" ? (
    <div className="mx-auto max-w-[1280px] overflow-hidden rounded-xl border border-kumo-line">
      <div className="p-8">
        <Story />
      </div>
    </div>
  ) : (
    <div className="mx-auto max-w-[400px] rounded-[2.5rem] border-8 border-kumo-fill p-4">
      <Story />
    </div>
  );

type Args = {
  data: typeof data;
  locale: string;
  frame: "phone" | "desktop";
};

const meta: Meta<Args> = {
  title: "Generic/ChangelogTimeline",
  component: ChangelogTimeline,
  decorators: [withFrame],
  args: { data, locale: "en", frame: "desktop" },
  argTypes: {
    frame: { control: "inline-radio", options: ["phone", "desktop"] },
  },
  render: ({ frame, ...props }) => <ChangelogTimeline key={frame} {...props} />,
};

export default meta;
type Story = StoryObj<Args>;
const hiddenEntry = '[id="release-v1.0.0-features-8"]';

export const Timeline: Story = {
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(
      canvas.getByRole("heading", { level: 2, name: "1.0.0" }),
    ).toBeVisible();
    await expect(canvas.getByText("Jan 1, 2026")).toBeVisible();
    await expect(
      canvas.getByRole("heading", { name: "Breaking changes" }),
    ).toBeVisible();
    await expect(canvas.getByText("Cadmus Fork")).toBeVisible();
    await expect(canvas.getByText("Show all 9")).toBeVisible();
    await expect(
      canvasElement.querySelectorAll("[data-changelog-item]"),
    ).toHaveLength(11);
    await expect(canvasElement.querySelector(hiddenEntry)).not.toBeNull();
  },
};

export const ShowAll: Story = {
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const hidden = canvasElement.querySelector(hiddenEntry);
    await expect(hidden).not.toBeVisible();
    await userEvent.click(canvas.getByText("Show all 9"));
    await expect(hidden).toBeVisible();
    await expect(canvas.getByText("Show fewer")).toBeVisible();
  },
};

export const HashRevealsCollapsedEntry: Story = {
  play: async ({ canvasElement }) => {
    try {
      window.location.hash = "#release-v1.0.0-features-8";
      window.dispatchEvent(new Event("hashchange"));
      const target = canvasElement.querySelector(hiddenEntry);
      await expect(target).toBeVisible();
      await expect(
        canvasElement.querySelector('[data-changelog-collapse="features"]'),
      ).toHaveProperty("open", true);
    } finally {
      window.history.replaceState(null, "", window.location.pathname);
      window.dispatchEvent(new Event("hashchange"));
    }
  },
};

export const CopyLink: Story = {
  play: async ({ canvasElement }) => {
    const writes: string[] = [];
    Object.defineProperty(navigator, "clipboard", {
      configurable: true,
      value: { writeText: async (text: string) => writes.push(text) },
    });
    const canvas = within(canvasElement);
    const button = canvas.getByRole("button", { name: "Copy link to 1.0.0" });
    await userEvent.click(button);
    await expect(writes[0] ?? "").toContain("#release-v1.0.0");
    await expect(button).toHaveAttribute("title", "Copied");
  },
};

export const PhoneTimeline: Story = {
  args: { frame: "phone" },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(
      canvas.getByRole("heading", { level: 2, name: "1.0.0" }),
    ).toBeVisible();
    await expect(canvas.getByText("Show all 9")).toBeVisible();
  },
};
