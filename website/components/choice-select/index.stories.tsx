import { useState } from "react";
import type { Meta, StoryObj } from "@storybook/nextjs-vite";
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
  title: "Components/ChoiceSelect",
  component: Controlled,
  parameters: { layout: "centered" },
  args: { value: "light", disabled: false },
};

export default meta;
type Story = StoryObj<typeof Controlled>;

export const WithSelection: Story = {};
export const Placeholder: Story = { args: { value: "" } };
export const Disabled: Story = { args: { disabled: true } };
