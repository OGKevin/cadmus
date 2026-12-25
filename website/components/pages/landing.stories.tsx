import type { Meta, StoryObj } from "@storybook/nextjs-vite";
import { expect, within } from "storybook/test";
import { LandingPage } from "./landing";

const meta: Meta<typeof LandingPage> = {
  title: "Home/Page",
  component: LandingPage,
  parameters: { layout: "fullscreen", pageChrome: true },
};

export default meta;
type Story = StoryObj<typeof LandingPage>;

async function assertLanding(canvasElement: HTMLElement) {
  const canvas = within(canvasElement);
  expect(
    canvas.getByRole("heading", { level: 1, name: "Cadmus" }),
  ).toBeVisible();
  expect(
    canvas.getByText("Alternative reading application for Kobo e-readers"),
  ).toBeVisible();
  expect(
    canvas.getByText("This is an imitation, not the real Cadmus app."),
  ).toBeVisible();

  const actions = [
    ["View on GitHub", "https://github.com/ogkevin/cadmus"],
    ["Discord", "https://discord.gg/3AJHp6rV5a"],
    [/^Latest Release/, "https://github.com/ogkevin/cadmus/releases/latest"],
  ] as const;
  for (const [name, href] of actions) {
    const link = canvas.getByRole("link", { name });
    expect(link).toHaveAttribute("href", href);
  }

  const docs = [
    [/^User Guide/, "/en/guide/"],
    [/^Translations/, "https://crowdin.com/project/cadmus"],
    [/^API Explorer/, "/en/api-explorer/"],
    [/^Rust API/, "/en/api/cadmus_core/"],
    [/^Browser Component Library/, "/en/storybook/"],
    [/^Planning/, "https://github.com/users/OGKevin/projects/5/views/4"],
  ] as const;
  for (const [name, href] of docs) {
    const link = canvas.getByRole("link", { name });
    expect(link).toHaveAttribute("href", href);
  }

  const footerLinks = [
    ["Next.js", "https://nextjs.org/"],
    ["Fumadocs", "https://fumadocs.dev/"],
    ["kumo", "https://github.com/cloudflare/kumo"],
    ["storybook.", "https://github.com/storybookjs/storybook"],
  ] as const;
  for (const [name, href] of footerLinks) {
    const link = canvas.getByRole("link", { name });
    expect(link).toHaveAttribute("href", href);
  }
}

const play: NonNullable<Story["play"]> = async ({ canvasElement }) => {
  await assertLanding(canvasElement);
};

export const Landing: Story = { play };

export const LandingDark: Story = {
  globals: { theme: "dark" },
  play,
};

export const PhoneLanding: Story = {
  globals: { viewport: { value: "390px-844px", isRotated: false } },
  play,
};
