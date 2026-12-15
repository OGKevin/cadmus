import { useState } from "react";
import type { Meta, StoryObj } from "@storybook/nextjs-vite";
import { AutoSaveInput } from "@/components/auto-save-input";
import { MapPickerLeaflet } from "./index";

const meta: Meta<typeof MapPickerLeaflet> = {
  title: "Components/MapPickerLeaflet",
  component: MapPickerLeaflet,
  parameters: { layout: "centered" },
  args: { value: "52.3676, 4.9041", onPick: () => {} },
};

export default meta;
type Story = StoryObj<typeof MapPickerLeaflet>;

export const Picker: Story = {};

export const Empty: Story = { args: { value: "" } };

function WithInputDemo() {
  const [value, setValue] = useState("52.3676, 4.9041");
  return (
    <div className="flex items-center gap-2">
      <AutoSaveInput
        label="Coordinates"
        mode="coordinates"
        savedLabel="Saved"
        value={value}
        onUpdate={setValue}
      />
      <MapPickerLeaflet value={value} onPick={setValue} />
    </div>
  );
}

export const WithInput: Story = { render: () => <WithInputDemo /> };
