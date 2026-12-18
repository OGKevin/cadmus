import { useState } from "react";
import type { Meta, StoryObj } from "@storybook/nextjs-vite";
import { expect, screen, userEvent, waitFor, within } from "storybook/test";
import { settle } from "@/lib/story-test";
import { ChoiceSelect, type ChoiceOption } from "./index";

type Theme = "light" | "dark";

const options: ChoiceOption<Theme>[] = [
  { id: "light", label: "Light" },
  { id: "dark", label: "Dark" },
];

function Controlled({
  value,
  disabled,
}: {
  value: Theme | "";
  disabled: boolean;
}) {
  const [selected, setSelected] = useState<Theme | "">(value);
  return (
    <ChoiceSelect
      label="Theme"
      placeholder="Choose"
      disabled={disabled}
      options={options}
      value={selected}
      onUpdate={setSelected}
    />
  );
}

const meta: Meta<typeof Controlled> = {
  title: "Generic/ChoiceSelect",
  component: Controlled,
  tags: ["visual"],
  parameters: { layout: "centered" },
  args: { value: "light", disabled: false },
};

export default meta;
type Story = StoryObj<typeof Controlled>;

/**
 * Presses ArrowDown until the named option is highlighted. The popup ignores
 * keys until it has finished opening, which takes longer on slower browsers.
 */
async function highlightOption(listbox: HTMLElement, name: string) {
  const option = within(listbox).getByRole("option", { name });
  await waitFor(async () => {
    if (!option.hasAttribute("data-highlighted")) {
      await userEvent.keyboard("{ArrowDown}");
    }
    await expect(option).toHaveAttribute("data-highlighted");
  });
}

export const WithSelection: Story = {
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const trigger = canvas.getByRole("combobox", { name: "Theme" });
    await expect(trigger).toHaveTextContent("Light");
    await expect(trigger).toHaveAttribute("aria-expanded", "false");

    await userEvent.click(trigger);
    const listbox = await screen.findByRole("listbox");
    await expect(
      within(listbox).getByRole("option", { name: "Light" }),
    ).toBeVisible();
    await expect(
      within(listbox).getByRole("option", { name: "Dark" }),
    ).toBeVisible();
    await userEvent.click(
      within(listbox).getByRole("option", { name: "Dark" }),
    );
    await waitFor(() => expect(screen.queryByRole("listbox")).toBeNull());
    await expect(trigger).toHaveTextContent("Dark");

    await userEvent.click(trigger);
    await screen.findByRole("listbox");
    await userEvent.keyboard("{Escape}");
    await waitFor(() => expect(screen.queryByRole("listbox")).toBeNull());
    await expect(trigger).toHaveTextContent("Dark");
    await settle();
  },
};

export const Placeholder: Story = {
  args: { value: "" },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const trigger = canvas.getByRole("combobox", { name: "Theme" });
    await expect(trigger).toHaveTextContent("Choose");

    trigger.focus();
    await userEvent.keyboard("{Enter}");
    const listbox = await screen.findByRole("listbox");
    await highlightOption(listbox, "Dark");
    await userEvent.keyboard("{Enter}");
    await waitFor(() => expect(screen.queryByRole("listbox")).toBeNull());
    await expect(trigger).toHaveTextContent("Dark");
    await settle();
  },
};

export const Disabled: Story = {
  args: { disabled: true },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const trigger = canvas.getByRole("combobox", { name: "Theme" });
    await expect(trigger).toBeDisabled();
    await expect(trigger).toHaveTextContent("Light");
    await userEvent.click(trigger);
    await expect(screen.queryByRole("listbox")).toBeNull();
    await expect(screen.queryByRole("option")).toBeNull();
    await expect(trigger).toHaveAttribute("aria-expanded", "false");
  },
};
