import { Input } from "@cloudflare/kumo/components/input";
import type { Meta, StoryObj } from "@storybook/nextjs-vite";
import { expect, screen, userEvent, waitFor, within } from "storybook/test";
import { settle } from "@/lib/story-test";
import { LabeledField } from "./index";

const meta: Meta<typeof LabeledField> = {
  title: "Generic/LabeledField",
  component: LabeledField,
  tags: ["visual"],
  parameters: { layout: "centered" },
  args: {
    caption: "Library name",
    children: <Input aria-label="Library name" defaultValue="Books" />,
  },
};

export default meta;
type Story = StoryObj<typeof LabeledField>;

export const Plain: Story = {
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(canvas.getByText("Library name")).toBeVisible();
    await expect(
      canvas.getByRole("textbox", { name: "Library name" }),
    ).toHaveValue("Books");
  },
};

export const WithHelp: Story = {
  args: { help: <span>Shown in the library switcher.</span> },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const helpText = "Shown in the library switcher.";
    await expect(screen.queryByText(helpText)).toBeNull();
    await userEvent.tab();
    await expect(
      canvas.getByRole("button", { name: "More information" }),
    ).toHaveFocus();
    await waitFor(() => expect(screen.getByText(helpText)).toBeVisible());
    await userEvent.keyboard("{Escape}");
    await waitFor(() => expect(screen.queryByText(helpText)).toBeNull());
    await settle();
  },
};
