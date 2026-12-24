import type { Meta, StoryObj } from "@storybook/nextjs-vite";
import { RootProvider } from "fumadocs-ui/provider/next";
import { expect, userEvent, within } from "storybook/test";
import { ThemeDesktopControl, ThemePhoneMenu } from "./theme-control";
import "./guide.css";

type Args = { variant: "phone" | "desktop" };

const meta: Meta<Args> = {
  title: "Site/Guide theme control",
  component: ThemePhoneMenu,
  decorators: [
    (Story) => (
      <RootProvider
        search={{ enabled: false }}
        theme={{ hotKey: false, attribute: ["class", "data-mode"] }}
      >
        <Story />
      </RootProvider>
    ),
  ],
  parameters: { layout: "centered", pageChrome: false },
  args: { variant: "phone" },
  argTypes: {
    variant: { control: "inline-radio", options: ["phone", "desktop"] },
  },
  render: ({ variant }) =>
    variant === "phone" ? <ThemePhoneMenu /> : <ThemeDesktopControl />,
};

export default meta;
type Story = StoryObj<Args>;

export const PhoneMenu: Story = {
  play: async ({ canvasElement }) => {
    localStorage.removeItem("theme");
    const canvas = within(canvasElement);
    const trigger = canvas.getByRole("button", { name: "Change theme" });
    await userEvent.click(trigger);
    const menu = canvas.getByRole("menu", { name: "Change theme" });
    const options = within(menu).getAllByRole("menuitemradio");
    expect(options.map((option) => option.textContent)).toEqual([
      "Light",
      "Dark",
      "System",
    ]);
    expect(options[2]).toHaveAttribute("aria-checked", "true");
    await userEvent.click(
      within(menu).getByRole("menuitemradio", { name: "Dark" }),
    );
    expect(localStorage.getItem("theme")).toBe("dark");
    expect(trigger).toHaveAttribute("aria-expanded", "false");
    localStorage.removeItem("theme");
  },
};

export const DesktopControl: Story = {
  args: { variant: "desktop" },
  play: async ({ canvasElement }) => {
    localStorage.removeItem("theme");
    const canvas = within(canvasElement);
    const group = canvas.getByRole("group", { name: "Change theme" });
    expect(
      within(group).getByRole("button", { name: "System" }),
    ).toHaveAttribute("aria-pressed", "true");
    await userEvent.click(within(group).getByRole("button", { name: "Light" }));
    expect(localStorage.getItem("theme")).toBe("light");
    expect(
      within(group).getByRole("button", { name: "Light" }),
    ).toHaveAttribute("aria-pressed", "true");
    localStorage.removeItem("theme");
  },
};
