import type { Meta, StoryObj } from "@storybook/nextjs-vite";
import { Text } from "@cloudflare/kumo/components/text";
import { expect, waitFor } from "storybook/test";
import { ScrollArea } from "./index";

const rows = (count: number) =>
  Array.from({ length: count }, (_, index) => (
    <Text key={index}>Row {index + 1}</Text>
  ));

const meta: Meta<typeof ScrollArea> = {
  title: "Generic/ScrollArea",
  component: ScrollArea,
  args: {
    edge: "inside",
    className: "h-64 rounded-xl border border-kumo-line",
    contentClassName: "flex flex-col gap-2 p-4",
    children: rows(40),
  },
  argTypes: {
    edge: { control: "inline-radio", options: ["gutter", "inside"] },
    children: { control: false },
  },
};

export default meta;
type Story = StoryObj<typeof ScrollArea>;

const thumbOf = (root: HTMLElement) =>
  root.querySelector<HTMLElement>('[data-orientation="vertical"] > *');

export const Inside: Story = {
  play: async ({ canvasElement }) => {
    await waitFor(() => expect(thumbOf(canvasElement)).not.toBeNull());
    const thumb = thumbOf(canvasElement)!;
    const viewport = canvasElement.querySelector<HTMLElement>("[tabindex]")!;
    const atTop = thumb.getBoundingClientRect().top;
    viewport.scrollTop = viewport.scrollHeight;
    await waitFor(() =>
      expect(thumb.getBoundingClientRect().top).toBeGreaterThan(atTop + 50),
    );
    viewport.scrollTop = 0;
  },
};

export const Gutter: Story = {
  args: { edge: "gutter" },
  decorators: [
    (Story) => (
      <div className="px-6">
        <Story />
      </div>
    ),
  ],
};

export const NothingToScroll: Story = {
  args: { children: rows(2) },
  play: async ({ canvasElement }) => {
    await waitFor(() => expect(thumbOf(canvasElement)).toBeNull());
  },
};
