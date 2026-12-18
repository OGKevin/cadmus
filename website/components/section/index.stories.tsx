import type { Meta, StoryObj } from "@storybook/nextjs-vite";
import { GitBranchIcon } from "@phosphor-icons/react";
import { Button } from "@cloudflare/kumo/components/button";
import { Text } from "@cloudflare/kumo/components/text";
import { expect, fn, userEvent, within } from "storybook/test";
import { settle } from "@/lib/story-test";
import { Section } from "./index";

const onRefresh = fn();

const meta: Meta<typeof Section> = {
  title: "Generic/Section",
  component: Section,
  tags: ["visual"],
  parameters: { layout: "padded" },
  args: {
    icon: <GitBranchIcon size={18} />,
    title: "Main branch",
    children: <Text variant="secondary">Section body</Text>,
  },
};

export default meta;
type Story = StoryObj<typeof Section>;

export const Default: Story = {
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(
      canvas.getByRole("heading", { level: 2, name: "Main branch" }),
    ).toBeVisible();
    await expect(canvas.getByText("Section body")).toBeVisible();
    await expect(canvas.queryByRole("button")).toBeNull();
  },
};

export const WithAction: Story = {
  args: {
    action: (
      <Button size="sm" variant="ghost" onClick={onRefresh}>
        Refresh
      </Button>
    ),
  },
  play: async ({ canvasElement }) => {
    onRefresh.mockClear();
    const canvas = within(canvasElement);
    await expect(
      canvas.getByRole("heading", { level: 2, name: "Main branch" }),
    ).toBeVisible();
    await expect(canvas.getByText("Section body")).toBeVisible();
    await userEvent.click(canvas.getByRole("button", { name: "Refresh" }));
    await expect(onRefresh).toHaveBeenCalledOnce();
    await settle();
  },
};
