import { useState, type ComponentProps } from "react";
import type { Meta, StoryObj } from "@storybook/nextjs-vite";
import { AutoSaveInput } from "./index";

function Controlled(
  props: Omit<ComponentProps<typeof AutoSaveInput>, "onUpdate">,
) {
  const [value, setValue] = useState(props.value);
  return <AutoSaveInput {...props} value={value} onUpdate={setValue} />;
}

const meta: Meta<typeof AutoSaveInput> = {
  title: "Components/AutoSaveInput",
  component: AutoSaveInput,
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

export const Text: Story = {};
export const Integer: Story = {
  args: { label: "Settings to keep", mode: "integer", value: "3" },
};
export const Number: Story = {
  args: { label: "Wi-Fi idle", mode: "number", value: "5.0" },
};
export const Hostname: Story = {
  args: { label: "NTP server", mode: "hostname", value: "pool.ntp.org" },
};
export const Coordinates: Story = {
  args: { label: "Location", mode: "coordinates", value: "52.37, 4.90" },
};
export const Disabled: Story = { args: { disabled: true } };
