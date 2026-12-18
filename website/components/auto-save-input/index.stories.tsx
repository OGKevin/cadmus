import { useState, type ComponentProps } from "react";
import type { Meta, StoryObj } from "@storybook/nextjs-vite";
import { expect, userEvent, waitFor, within } from "storybook/test";
import { replaceText, settle } from "@/lib/story-test";
import { AutoSaveInput } from "./index";

function Controlled(
  props: Omit<ComponentProps<typeof AutoSaveInput>, "onUpdate">,
) {
  const [value, setValue] = useState(props.value);
  return <AutoSaveInput {...props} value={value} onUpdate={setValue} />;
}

const meta: Meta<typeof AutoSaveInput> = {
  title: "Generic/AutoSaveInput",
  component: AutoSaveInput,
  tags: ["visual"],
  parameters: { layout: "centered" },
  args: {
    label: "Value",
    mode: "text",
    savedLabel: "Saved",
    value: "Cadmus",
  },
  render: (args) => <Controlled {...args} />,
};

export default meta;
type Story = StoryObj<typeof AutoSaveInput>;

export const Text: Story = {
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const input = canvas.getByRole("textbox", { name: "Value" });
    await expect(input).toHaveValue("Cadmus");
    await expect(canvas.queryByText("Saved")).toBeNull();

    await replaceText(input, "Shelf");
    await expect(input).toHaveValue("Shelf");
    await expect(canvas.queryByText("Saved")).toBeNull();

    await userEvent.tab();
    await waitFor(() => expect(canvas.getByText("Saved")).toBeInTheDocument());
    await expect(input).toHaveValue("Shelf");

    const savedIcon = canvasElement.querySelector(".companion-saved");
    await replaceText(input, "Shelf 2");
    await waitFor(
      () => {
        const nextIcon = canvasElement.querySelector(".companion-saved");
        expect(nextIcon).not.toBeNull();
        expect(nextIcon).not.toBe(savedIcon);
      },
      { timeout: 2000 },
    );
    await expect(input).toHaveValue("Shelf 2");
    await settle();
  },
};

export const Integer: Story = {
  args: { label: "Settings to keep", mode: "integer", value: "3" },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const input = canvas.getByRole("textbox", { name: "Settings to keep" });
    await expect(input).toHaveValue("3");

    await userEvent.clear(input);
    await userEvent.type(input, "abc");
    await expect(input).toHaveValue("");
    await userEvent.type(input, "12");
    await expect(input).toHaveValue("12");

    await userEvent.tab();
    await waitFor(() => expect(canvas.getByText("Saved")).toBeInTheDocument());
    await expect(input).toHaveValue("12");

    await userEvent.clear(input);
    await userEvent.tab();
    await expect(input).toHaveValue("12");
    await settle();
  },
};

export const Number: Story = {
  args: { label: "Wi-Fi idle", mode: "number", value: "5.0" },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const input = canvas.getByRole("textbox", { name: "Wi-Fi idle" });
    await expect(input).toHaveValue("5.0");

    await replaceText(input, "4.25");
    await expect(input).toHaveValue("4.25");
    await userEvent.tab();
    await waitFor(() => expect(canvas.getByText("Saved")).toBeInTheDocument());
    await expect(input).toHaveValue("4.25");

    await replaceText(input, "4.2.5");
    await expect(input).toHaveValue("4.25");
    await settle();
  },
};

export const Hostname: Story = {
  args: { label: "NTP server", mode: "hostname", value: "pool.ntp.org" },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const input = canvas.getByRole("textbox", { name: "NTP server" });
    await expect(input).toHaveValue("pool.ntp.org");

    await replaceText(input, "ntp.example.com");
    await userEvent.tab();
    await waitFor(() => expect(canvas.getByText("Saved")).toBeInTheDocument());
    await expect(input).toHaveValue("ntp.example.com");

    await replaceText(input, "bad-");
    await expect(input).toHaveValue("bad-");
    await userEvent.tab();
    await expect(input).toHaveValue("ntp.example.com");
    await settle();
  },
};

export const Coordinates: Story = {
  args: { label: "Location", mode: "coordinates", value: "52.37, 4.90" },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const input = canvas.getByRole("textbox", { name: "Location" });
    await expect(input).toHaveValue("52.37, 4.90");

    await replaceText(input, "10.00, 20.00");
    await userEvent.tab();
    await waitFor(() => expect(canvas.getByText("Saved")).toBeInTheDocument());
    await expect(input).toHaveValue("10.00, 20.00");

    await replaceText(input, "10,");
    await expect(input).toHaveValue("10,");
    await userEvent.tab();
    await expect(input).toHaveValue("10.00, 20.00");
    await settle();
  },
};

export const Disabled: Story = {
  args: { disabled: true },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const input = canvas.getByRole("textbox", { name: "Value" });
    await expect(input).toBeDisabled();
    await expect(input).toHaveValue("Cadmus");
    await userEvent.click(input);
    await userEvent.keyboard("X");
    await expect(input).toHaveValue("Cadmus");
    await expect(canvas.queryByText("Saved")).toBeNull();
  },
};
