import { useState, type ComponentProps } from "react";
import type { Meta, StoryObj } from "@storybook/nextjs-vite";
import { ChoiceSelect } from "./index";

const options = [
  { id: "light", label: "Light" },
  { id: "dark", label: "Dark" },
];

function Controlled(
  props: Omit<ComponentProps<typeof ChoiceSelect>, "onUpdate">,
) {
  const [selected, setSelected] = useState(props.choice.selected);
  return (
    <ChoiceSelect
      {...props}
      choice={{ ...props.choice, selected }}
      onUpdate={setSelected}
    />
  );
}

const meta: Meta<typeof ChoiceSelect> = {
  title: "Components/ChoiceSelect",
  component: ChoiceSelect,
  parameters: { layout: "centered" },
  args: {
    label: "Theme",
    placeholder: "Choose",
    disabled: false,
    choice: { selected: "light", options },
  },
  render: (args) => <Controlled {...args} />,
};

export default meta;
type Story = StoryObj<typeof ChoiceSelect>;

export const WithSelection: Story = {};
export const Placeholder: Story = {
  args: { choice: { selected: "", options } },
};
export const Disabled: Story = { args: { disabled: true } };
