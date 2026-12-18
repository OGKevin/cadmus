import { useState } from "react";
import type { Meta, StoryObj } from "@storybook/nextjs-vite";
import { expect, fn, screen, userEvent, waitFor, within } from "storybook/test";
import { AutoSaveInput } from "@/components/auto-save-input";
import { inDialog, replaceText } from "@/lib/story-test";
import { MapPickerLeaflet } from "./index";

const onPick = fn();

const meta: Meta<typeof MapPickerLeaflet> = {
  title: "Generic/MapPickerLeaflet",
  component: MapPickerLeaflet,
  parameters: { layout: "centered" },
  args: { value: "52.3676, 4.9041", onPick },
};

export default meta;
type Story = StoryObj<typeof MapPickerLeaflet>;

export const Picker: Story = {
  play: async ({ canvasElement }) => {
    onPick.mockClear();
    const canvas = within(canvasElement);
    await userEvent.click(canvas.getByRole("button", { name: "Pick on map" }));
    const dialog = await inDialog();
    expect(dialog.getByText("Pick a location")).toBeVisible();
    expect(
      dialog.getByText(
        "Click the map or drag the marker to choose a location.",
      ),
    ).toBeVisible();
    expect(dialog.getByText("52.3676, 4.9041")).toBeVisible();
    const use = dialog.getByRole("button", { name: "Use this location" });
    expect(use).toBeEnabled();
    await userEvent.click(use);
    expect(onPick).toHaveBeenCalledOnce();
    expect(onPick).toHaveBeenCalledWith("52.3676, 4.9041");
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());

    await userEvent.click(canvas.getByRole("button", { name: "Pick on map" }));
    const reopened = await inDialog();
    await userEvent.click(reopened.getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(onPick).toHaveBeenCalledOnce();
  },
};

export const Empty: Story = {
  args: { value: "" },
  play: async ({ canvasElement }) => {
    onPick.mockClear();
    const canvas = within(canvasElement);
    await userEvent.click(canvas.getByRole("button", { name: "Pick on map" }));
    const dialog = await inDialog();
    expect(dialog.getByText("-")).toBeVisible();
    expect(
      dialog.getByRole("button", { name: "Use this location" }),
    ).toBeDisabled();
    await userEvent.click(dialog.getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(onPick).not.toHaveBeenCalled();
  },
};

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

export const WithInput: Story = {
  render: () => <WithInputDemo />,
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const input = canvas.getByLabelText("Coordinates");
    expect(input).toHaveValue("52.3676, 4.9041");
    await replaceText(input, "10.0000, 20.0000");
    expect(input).toHaveValue("10.0000, 20.0000");
    await userEvent.tab();
    expect(await canvas.findByText("Saved")).toBeVisible();
    expect(input).toHaveValue("10.0000, 20.0000");
    await userEvent.click(canvas.getByRole("button", { name: "Pick on map" }));
    const dialog = await inDialog();
    expect(dialog.getByText("10.0000, 20.0000")).toBeVisible();
    await userEvent.click(dialog.getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  },
};
