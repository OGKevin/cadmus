import { LinkButton } from "@cloudflare/kumo/components/button";
import type { Meta, StoryObj } from "@storybook/nextjs-vite";
import { expect, within } from "storybook/test";
import { Actions } from "./index";
import {
  Github as GithubAction,
  GitHubRelease as GithubReleaseAction,
} from "./github";
import { GithubLogoIcon } from "@phosphor-icons/react";
import { Discord as DiscordAction } from "./discord";

const meta: Meta<typeof Actions> = {
  title: "Generic/Actions",
  component: Actions,
};

export default meta;
type Story = StoryObj<typeof Actions>;

export const Github: Story = {
  tags: ["visual"],
  render: () => <GithubAction />,
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const link = canvas.getByRole("link", { name: "View on GitHub" });
    expect(link).toBeVisible();
    expect(link).toHaveAttribute("href", "https://github.com/ogkevin/cadmus");
  },
};

export const Generic: Story = {
  tags: ["visual"],
  args: {
    children: (
      <LinkButton
        href="https://github.com"
        variant="ghost"
        size="lg"
        external
        icon={<GithubLogoIcon weight="fill" />}
      >
        View on GitHub
      </LinkButton>
    ),
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const link = canvas.getByRole("link", { name: "View on GitHub" });
    expect(link).toBeVisible();
    expect(link).toHaveAttribute("href", "https://github.com");
  },
};

export const Discord: Story = {
  tags: ["visual"],
  render: () => <DiscordAction />,
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const link = canvas.getByRole("link", { name: "Discord" });
    expect(link).toBeVisible();
    expect(link).toHaveAttribute("href", "https://discord.gg/3AJHp6rV5a");
  },
};

export const GithubRelease: Story = {
  render: () => <GithubReleaseAction />,
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const link = canvas.getByRole("link", { name: /^Latest Release/ });
    expect(link).toBeVisible();
    expect(link).toHaveAttribute(
      "href",
      "https://github.com/ogkevin/cadmus/releases/latest",
    );
  },
};
