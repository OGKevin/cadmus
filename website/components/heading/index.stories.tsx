import type { Meta, StoryObj } from "@storybook/nextjs-vite";
import { expect, within } from "storybook/test";
import { Heading } from "./index";
import { Cadmus as CadmusHeading } from "./cadmus";

const meta: Meta<typeof Heading> = {
  title: "Generic/Heading",
  component: Heading,
  tags: ["visual"],
};

export default meta;
type Story = StoryObj<typeof Heading>;

export const Cadmus: Story = {
  render: () => <CadmusHeading />,
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    expect(
      canvas.getByRole("heading", { level: 1, name: "Cadmus" }),
    ).toBeVisible();
    expect(
      canvas.getByText("Alternative reading application for Kobo e-readers"),
    ).toBeVisible();
  },
};
