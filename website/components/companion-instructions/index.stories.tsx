import type { Meta, StoryObj } from "@storybook/nextjs-vite";
import { expect, within } from "storybook/test";
import { CompanionInstructions } from "./index";

const meta: Meta<typeof CompanionInstructions> = {
  title: "Companion/Connection/Instructions",
  component: CompanionInstructions,
  tags: ["visual"],
};

export default meta;
type Story = StoryObj<typeof CompanionInstructions>;

export const Panel: Story = {
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(
      canvas.getByText(
        "Turn Companion on, then open the address shown on your e-reader.",
      ),
    ).toBeVisible();
    await expect(canvas.queryByRole("button")).not.toBeInTheDocument();
    await expect(canvas.queryByRole("link")).not.toBeInTheDocument();
  },
};
