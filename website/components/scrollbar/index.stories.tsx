import { Text } from "@cloudflare/kumo/components/text";
import type { Meta, StoryObj } from "@storybook/nextjs-vite";
import { useRef, useState } from "react";
import { expect, userEvent, waitFor, within } from "storybook/test";
import { Scrollbar } from "./index";
import { ScrollArea } from "@/components/scroll-area";

const HEADER_HEIGHT = 40;

const meta: Meta<typeof Scrollbar> = {
  title: "Generic/Scrollbar",
  component: Scrollbar,
};
export default meta;
type Story = StoryObj<typeof Scrollbar>;

function Lines({ count, wide }: { count: number; wide?: boolean }) {
  return (
    <div className={wide ? "w-[2000px]" : undefined}>
      {Array.from({ length: count }, (_, index) => (
        <Text key={index}>{`Line ${index}`}</Text>
      ))}
    </div>
  );
}

function ElementExample({ wide }: { wide?: boolean }) {
  const scrollRef = useRef<HTMLDivElement>(null);
  return (
    <ScrollArea
      scrollRef={scrollRef}
      data-scroller
      className="h-80 rounded-lg ring ring-kumo-line"
    >
      <Lines count={80} wide={wide} />
    </ScrollArea>
  );
}

async function expectShowsAndHides(
  target: Element,
  bar: Element | null,
  scroll: ScrollToOptions,
) {
  expect(bar).toHaveAttribute("data-visible", "false");
  expect(bar).toHaveAttribute("data-scrollable", "true");
  target.scrollTo(scroll);
  await waitFor(() => expect(bar).toHaveAttribute("data-visible", "true"));
  await waitFor(() => expect(bar).toHaveAttribute("data-visible", "false"), {
    timeout: 2000,
  });
  target.scrollTo({ top: 0, left: 0 });
}

/** How the guide uses it: the bar scrolls the page. */
export const Page: Story = {
  render: () => (
    <>
      <Lines count={80} />
      <Scrollbar />
    </>
  ),
  play: async ({ canvasElement }) => {
    await expectShowsAndHides(
      document.documentElement,
      canvasElement.querySelector('[data-page="true"]'),
      { top: 200 },
    );
  },
};

/** How the log viewer uses it: the bars scroll one element. */
export const Element: Story = {
  render: () => <ElementExample wide />,
  play: async ({ canvasElement }) => {
    const scroller = canvasElement.querySelector("[data-scroller]");
    if (!scroller) throw new Error("no scroller");
    const vertical = canvasElement.querySelector('[data-axis="y"]');
    const horizontal = canvasElement.querySelector('[data-axis="x"]');
    await expectShowsAndHides(scroller, horizontal, { left: 200 });
    await expectShowsAndHides(scroller, vertical, { top: 200 });
  },
};

export const NoOverflowSideways: Story = {
  render: () => <ElementExample />,
  play: async ({ canvasElement }) => {
    const scroller = canvasElement.querySelector("[data-scroller]");
    if (!scroller) throw new Error("no scroller");
    const horizontal = canvasElement.querySelector('[data-axis="x"]');
    const vertical = canvasElement.querySelector('[data-axis="y"]');
    expect(horizontal).toHaveAttribute("data-scrollable", "false");
    expect(horizontal).toHaveAttribute("data-visible", "false");
    await expectShowsAndHides(scroller, vertical, { top: 200 });
  },
};

function StickyExample() {
  const scrollRef = useRef<HTMLDivElement>(null);
  return (
    <ScrollArea
      scrollRef={scrollRef}
      headerHeight={HEADER_HEIGHT}
      data-sticky-scroller
      className="h-80 rounded-lg ring ring-kumo-line"
    >
      <div
        className="sticky top-0 z-10 flex items-center bg-kumo-base px-2"
        style={{ height: HEADER_HEIGHT }}
      >
        <Text>Sticky header</Text>
      </div>
      <Lines count={80} />
    </ScrollArea>
  );
}

export const StickyHeader: Story = {
  render: () => <StickyExample />,
  play: async ({ canvasElement }) => {
    const scroller = canvasElement.querySelector("[data-sticky-scroller]");
    const bar = canvasElement.querySelector('[data-axis="y"]');
    const area = scroller?.parentElement;
    if (!scroller || !bar || !area) throw new Error("missing scroll area");
    const offset =
      bar.getBoundingClientRect().top - area.getBoundingClientRect().top;
    expect(Math.round(offset)).toBe(HEADER_HEIGHT);
    await expectShowsAndHides(scroller, bar, { top: 200 });
  },
};

function GrowingExample() {
  const scrollRef = useRef<HTMLDivElement>(null);
  const [rows, setRows] = useState(8);
  return (
    <div className="flex flex-col gap-3">
      <button
        type="button"
        className="self-start rounded-md border border-kumo-line px-3 py-1 text-sm"
        onClick={() => setRows((count) => count + 20)}
      >
        Add rows
      </button>
      <ScrollArea
        scrollRef={scrollRef}
        data-growing-scroller
        className="h-80 rounded-lg ring ring-kumo-line"
      >
        <Lines count={rows} />
      </ScrollArea>
    </div>
  );
}

export const GrowingContent: Story = {
  render: () => <GrowingExample />,
  play: async ({ canvasElement }) => {
    const scroller = canvasElement.querySelector("[data-growing-scroller]");
    const bar = canvasElement.querySelector('[data-axis="y"]');
    if (!scroller || !bar) throw new Error("missing scroll area");
    expect(bar).toHaveAttribute("data-scrollable", "false");
    expect(bar).toHaveAttribute("data-visible", "false");
    const button = within(canvasElement).getByRole("button", {
      name: "Add rows",
    });
    for (let index = 0; index < 5; index++) {
      await userEvent.click(button);
    }
    await waitFor(() => expect(bar).toHaveAttribute("data-scrollable", "true"));
    expect(bar).toHaveAttribute("data-visible", "false");
    await expectShowsAndHides(scroller, bar, { top: 200 });
  },
};
