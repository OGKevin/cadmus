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

const verticalBar = (root: HTMLElement) =>
  root.querySelector<HTMLElement>('.scrollbar[data-axis="y"]');

const scrollerOf = (root: HTMLElement) =>
  root.querySelector<HTMLElement>(".overflow-auto");

export const Inside: Story = {
  play: async ({ canvasElement }) => {
    const bar = verticalBar(canvasElement);
    await waitFor(() => expect(bar).not.toBeNull());
    expect(bar).toHaveAttribute("data-scrollable", "true");
    const thumb = bar!.querySelector<HTMLElement>(".scrollbar-thumb")!;
    const viewport = scrollerOf(canvasElement)!;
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
  play: async ({ canvasElement }) => {
    const bar = verticalBar(canvasElement);
    await waitFor(() => expect(bar).not.toBeNull());
    const scroller = scrollerOf(canvasElement)!;
    expect(bar!.getBoundingClientRect().left).toBeGreaterThanOrEqual(
      scroller.getBoundingClientRect().right,
    );
  },
};

export const NothingToScroll: Story = {
  args: { children: rows(2) },
  play: async ({ canvasElement }) => {
    const bar = verticalBar(canvasElement);
    await waitFor(() => expect(bar).not.toBeNull());
    expect(bar).toHaveAttribute("data-scrollable", "false");
  },
};

export const AncestorMaxHeight: Story = {
  args: { className: "rounded-xl border border-kumo-line" },
  render: (args) => (
    <div className="flex max-h-64 flex-col">
      <ScrollArea {...args} />
    </div>
  ),
  play: async ({ canvasElement }) => {
    const bar = verticalBar(canvasElement);
    await waitFor(() => expect(bar).toHaveAttribute("data-scrollable", "true"));
    const scroller = scrollerOf(canvasElement)!;
    expect(scroller.scrollHeight).toBeGreaterThan(scroller.clientHeight);
    scroller.scrollTop = 100;
    await waitFor(() => expect(scroller.scrollTop).toBeGreaterThan(0));
  },
};
