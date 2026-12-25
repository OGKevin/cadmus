import type { Meta, StoryObj } from "@storybook/nextjs-vite";
import { NextIntlClientProvider } from "next-intl";
import { renderToString } from "react-dom/server";
import { expect, userEvent, waitFor, within } from "storybook/test";
import messages from "../../messages/en.json";
import { DeviceDemo, type DeviceDemoProps } from "./index";
import { demoBooks } from "./library";
import { shelfPageCount } from "./state";

const phoneViewport = {
  viewport: { value: "390px-844px", isRotated: false },
};

const firstBook = demoBooks[0];
const lastShelfPage = shelfPageCount(demoBooks) - 1;

const meta: Meta<DeviceDemoProps> = {
  title: "Home/DeviceDemo",
  component: DeviceDemo,
  argTypes: {
    initialBody: {
      control: "inline-radio",
      options: ["auto", "black", "white"],
      mapping: { auto: undefined },
    },
    initialInverted: { control: "boolean" },
    initialState: { control: false },
    autoplay: { control: "boolean" },
  },
  args: { autoplay: false },
  render: (args) => (
    <div className="mx-auto w-full max-w-[448px]">
      <DeviceDemo
        key={`${args.initialBody}-${args.initialInverted}-${args.autoplay}`}
        {...args}
      />
    </div>
  ),
};

export default meta;
type Story = StoryObj<DeviceDemoProps>;

export const Library: Story = {};

export const French: Story = {
  globals: { locale: "fr" },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    expect(canvas.getByText("The Time Machine")).toBeVisible();
  },
};

export const LibraryItalian: Story = {
  globals: { locale: "it" },
};

export const LibraryLastPage: Story = {
  args: { initialState: { shelfPage: lastShelfPage } },
};

export const Reading: Story = {
  args: {
    initialState: { view: "reader", bookId: firstBook.id, page: 0 },
  },
};

export const ReadingWithBars: Story = {
  args: {
    initialState: {
      view: "reader",
      bookId: firstBook.id,
      page: 0,
      bars: true,
    },
  },
};

export const ReadingChapterStart: Story = {
  args: {
    initialState: { view: "reader", bookId: firstBook.id, page: 3 },
  },
};

export const BlackBody: Story = {
  args: {
    initialBody: "black",
    initialState: { view: "reader", bookId: firstBook.id, page: 1 },
  },
};

export const Inverted: Story = {
  args: {
    initialInverted: true,
    initialState: { view: "reader", bookId: firstBook.id, page: 0, bars: true },
  },
};

export const PhoneDevice: Story = {
  globals: phoneViewport,
};

export const ChangeDevice: Story = {
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);

    await userEvent.click(
      canvas.getByRole("button", { name: "Switch to the black device" }),
    );
    expect(
      canvas.getByRole("button", { name: "Switch to the white device" }),
    ).toBeVisible();

    const invert = canvas.getByRole("button", { name: "Invert colors" });
    expect(invert).toHaveAttribute("aria-pressed", "false");
    await userEvent.click(invert);
    expect(invert).toHaveAttribute("aria-pressed", "true");

    await userEvent.click(canvas.getByText("The Time Machine"));
    expect(
      canvas.getByText(/Hold one to jump a chapter/, {
        ignore: '[aria-hidden="true"]',
      }),
    ).toBeVisible();
    expect(invert).toHaveAttribute("aria-pressed", "true");
  },
};

export const ClickThrough: Story = {
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);

    await userEvent.click(canvas.getByRole("button", { name: "Next page" }));
    expect(canvas.getByText("Page 2 of 2 (50.0%)")).toBeVisible();
    await userEvent.click(
      canvas.getByRole("button", { name: "Previous page" }),
    );
    expect(canvas.getByText("Page 1 of 2 (0.0%)")).toBeVisible();

    await userEvent.click(canvas.getByText("The Time Machine"));
    expect(canvas.getByText("The Time Machine, page 1 of 9")).toBeVisible();

    await userEvent.click(canvas.getByRole("button", { name: "Next page" }));
    expect(canvas.getByText("The Time Machine, page 2 of 9")).toBeVisible();

    const next = canvas.getByRole("button", { name: "Next page" });
    await userEvent.pointer([{ keys: "[MouseLeft>]", target: next }]);
    await waitFor(
      () => {
        expect(canvas.getByText("The Time Machine, page 4 of 9")).toBeVisible();
      },
      { timeout: 2000 },
    );
    await userEvent.pointer([{ keys: "[/MouseLeft]", target: next }]);
    expect(canvas.getByText("The Time Machine, page 4 of 9")).toBeVisible();
    expect(canvas.queryByText("The Time Machine, page 5 of 9")).toBeNull();

    const previous = canvas.getByRole("button", { name: "Previous page" });
    await userEvent.pointer([{ keys: "[MouseLeft>]", target: previous }]);
    await waitFor(
      () => {
        expect(canvas.getByText("The Time Machine, page 1 of 9")).toBeVisible();
      },
      { timeout: 2000 },
    );
    await userEvent.pointer([{ keys: "[/MouseLeft]", target: previous }]);
    expect(canvas.getByText("The Time Machine, page 1 of 9")).toBeVisible();

    await userEvent.click(
      canvas.getByRole("button", { name: "Show or hide the bars" }),
    );
    expect(canvas.getByText("1/9 (0.0%)")).toBeVisible();
    await userEvent.click(
      canvas.getByRole("button", { name: "Back to library" }),
    );
    expect(canvas.getByText("Library, page 1 of 2")).toBeVisible();
  },
};

export const BlurDuringHold: Story = {
  args: {
    initialState: { view: "reader", bookId: firstBook.id, page: 0 },
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const user = userEvent.setup();
    const next = canvas.getByRole("button", { name: "Next page" });
    await user.pointer([{ keys: "[MouseLeft>]", target: next }]);
    await waitFor(
      () => {
        expect(canvas.getByText("The Time Machine, page 4 of 9")).toBeVisible();
      },
      { timeout: 2000 },
    );
    next.blur();
    await user.pointer([{ keys: "[/MouseLeft]", target: next }]);
    expect(canvas.getByText("The Time Machine, page 4 of 9")).toBeVisible();
    expect(canvas.queryByText("The Time Machine, page 5 of 9")).toBeNull();

    await user.click(next);
    expect(canvas.getByText("The Time Machine, page 5 of 9")).toBeVisible();
  },
};

export const Keyboard: Story = {
  args: {
    initialState: {
      view: "reader",
      bookId: firstBook.id,
      page: 0,
      bars: true,
    },
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const next = canvas.getByRole("button", { name: "Next page" });
    next.focus();
    expect(next).toHaveFocus();

    await userEvent.keyboard("{Enter}");
    expect(canvas.getByText(`${firstBook.title}, page 2 of 9`)).toBeVisible();
    expect(canvas.getByText("2/9 (11.1%)")).toBeVisible();

    await userEvent.keyboard(" ");
    expect(canvas.getByText(`${firstBook.title}, page 3 of 9`)).toBeVisible();
    expect(canvas.getByText("3/9 (22.2%)")).toBeVisible();
  },
};

export const Autoplay: Story = {
  args: { autoplay: true },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);

    await waitFor(
      () => {
        expect(canvas.getByText("Page 2 of 2 (50.0%)")).toBeVisible();
      },
      { timeout: 5000 },
    );
    expect(canvas.getByTestId("press-indicator")).toBeInTheDocument();

    await userEvent.click(canvas.getByRole("button", { name: "Next page" }));
    await waitFor(() => {
      expect(canvas.queryByTestId("press-indicator")).toBeNull();
    });
    expect(canvas.getByRole("button", { name: "Play the demo" })).toBeVisible();

    const { promise, resolve } = Promise.withResolvers<void>();
    setTimeout(resolve, 3000);
    await promise;
    expect(canvas.getByText("Page 2 of 2 (50.0%)")).toBeVisible();
    expect(canvas.getByRole("button", { name: "Play the demo" })).toBeVisible();
  },
};

export const ReducedMotion: Story = {
  args: { autoplay: true },
  beforeEach: () => {
    const original = window.matchMedia;
    window.matchMedia = ((query: string) => ({
      matches: query.includes("prefers-reduced-motion"),
      media: query,
      onchange: null,
      addEventListener: () => {},
      removeEventListener: () => {},
      addListener: () => {},
      removeListener: () => {},
      dispatchEvent: () => false,
    })) as typeof window.matchMedia;
    return () => {
      window.matchMedia = original;
    };
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);

    expect(canvas.getByRole("button", { name: "Play the demo" })).toBeVisible();
    const { promise, resolve } = Promise.withResolvers<void>();
    setTimeout(resolve, 500);
    await promise;
    expect(canvas.queryByTestId("press-indicator")).toBeNull();

    await userEvent.click(
      canvas.getByRole("button", { name: "Play the demo" }),
    );
    await waitFor(
      () => {
        expect(canvas.getByTestId("press-indicator")).toBeInTheDocument();
      },
      { timeout: 2000 },
    );
    expect(
      canvas.getByRole("button", { name: "Pause the demo" }),
    ).toBeVisible();
  },
};

export const Theme: Story = {
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const root = document.documentElement;
    const originalMode = root.dataset.mode;
    const screenFilter = () =>
      getComputedStyle(canvasElement.querySelector("[data-inverted]")!).filter;

    try {
      root.dataset.mode = "light";
      await waitFor(() => {
        expect(
          canvas.getByRole("button", { name: "Switch to the black device" }),
        ).toBeVisible();
        expect(screenFilter()).toBe("none");
      });

      root.dataset.mode = "dark";
      await waitFor(() => {
        expect(
          canvas.getByRole("button", { name: "Switch to the white device" }),
        ).toBeVisible();
        expect(screenFilter()).toBe("invert(1)");
      });

      await userEvent.click(
        canvas.getByRole("button", { name: "Switch to the white device" }),
      );
      expect(
        canvas.getByRole("button", { name: "Switch to the black device" }),
      ).toBeVisible();

      root.dataset.mode = "light";
      await waitFor(() => {
        expect(
          canvas.getByRole("button", { name: "Switch to the black device" }),
        ).toBeVisible();
        expect(screenFilter()).toBe("none");
      });

      root.dataset.mode = "dark";
      await waitFor(() => {
        expect(
          canvas.getByRole("button", { name: "Switch to the black device" }),
        ).toBeVisible();
        expect(screenFilter()).toBe("invert(1)");
      });
    } finally {
      if (originalMode === undefined) {
        delete root.dataset.mode;
      } else {
        root.dataset.mode = originalMode;
      }
    }
  },
};

/** The server HTML before React hydrates must already match the site theme. */
export const ThemeBeforeHydration: Story = {
  render: (args) => (
    <div
      dangerouslySetInnerHTML={{
        __html: renderToString(
          <NextIntlClientProvider locale="en" messages={messages}>
            <DeviceDemo {...args} />
          </NextIntlClientProvider>,
        ),
      }}
    />
  ),
  play: async ({ canvasElement }) => {
    const root = document.documentElement;
    const originalMode = root.dataset.mode;
    const surface = () =>
      getComputedStyle(
        canvasElement.querySelector("[data-device-body]")!.firstElementChild!,
      ).backgroundImage;
    const screenFilter = () =>
      getComputedStyle(canvasElement.querySelector("[data-inverted]")!).filter;

    try {
      root.dataset.mode = "light";
      expect(surface()).toContain("rgb(245, 244, 240)");
      expect(screenFilter()).toBe("none");

      root.dataset.mode = "dark";
      expect(surface()).toContain("rgb(44, 45, 48)");
      expect(screenFilter()).toBe("invert(1)");
    } finally {
      if (originalMode === undefined) {
        delete root.dataset.mode;
      } else {
        root.dataset.mode = originalMode;
      }
    }
  },
};
