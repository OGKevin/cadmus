import { useState } from "react";
import type { Meta, StoryObj } from "@storybook/nextjs-vite";
import { ChoiceSelect, type ChoiceOption } from "@/components/choice-select";
import { mockListDirectory } from "@/components/companion-categories/fixture";
import {
  type BuiltinImage,
  type Extension,
  type IntermissionImage,
  type Library,
  type LibraryFinishedAction,
  type RefreshRateOverride,
} from "@/lib/companion";
import { ExtensionChecks } from "./checks";
import { CoordinatesField } from "./coordinates";
import { FillColorControl } from "./fill-color";
import { FinishedHelp } from "./finished-help";
import { IntermissionImageControl } from "./image-choice";
import { SettingRow } from "./index";
import { LibraryPanel } from "./library";
import { NumberField } from "./number";
import { RefreshRateOverrides } from "./refresh-rate";
import { ToggleRow } from "./toggle";

const meta: Meta = {
  title: "Components/CompanionSetting",
  parameters: { layout: "padded" },
};

export default meta;
type Story = StoryObj<typeof meta>;

const finishedOptions: ChoiceOption<LibraryFinishedAction>[] = [
  { id: "LIBRARY_FINISHED_ACTION_INHERIT", label: "Inherit" },
  { id: "LIBRARY_FINISHED_ACTION_NOTIFY", label: "Notify" },
  { id: "LIBRARY_FINISHED_ACTION_CLOSE", label: "Close" },
  { id: "LIBRARY_FINISHED_ACTION_GO_TO_NEXT", label: "Go to next" },
];

const builtinOptions: ChoiceOption<BuiltinImage>[] = [
  { id: "BUILTIN_IMAGE_LOGO", label: "Logo" },
  { id: "BUILTIN_IMAGE_COVER", label: "Cover" },
  { id: "BUILTIN_IMAGE_CALENDAR", label: "Calendar" },
  { id: "BUILTIN_IMAGE_BLANK", label: "Blank" },
  { id: "BUILTIN_IMAGE_BLANK_INVERTED", label: "Blank (inverted)" },
];

function StatefulToggle({
  initial,
  disabled,
}: {
  initial: boolean;
  disabled: boolean;
}) {
  const [checked, setChecked] = useState(initial);
  return (
    <ToggleRow
      label="Sleep cover"
      checked={checked}
      disabled={disabled}
      onUpdate={setChecked}
    />
  );
}

export const ToggleOn: Story = {
  render: () => <StatefulToggle initial disabled={false} />,
};

export const ToggleDisabled: Story = {
  render: () => <StatefulToggle initial={false} disabled />,
};

function StatefulNumber({
  mode,
  initial,
}: {
  mode: "integer" | "number" | "rate";
  initial: number;
}) {
  const [value, setValue] = useState(initial);
  return (
    <SettingRow label="Auto power off (hours)">
      <NumberField
        label="Auto power off (hours)"
        mode={mode}
        value={value}
        disabled={false}
        onUpdate={setValue}
      />
    </SettingRow>
  );
}

export const IntegerField: Story = {
  render: () => <StatefulNumber mode="integer" initial={3} />,
};

export const NumberFieldStory: Story = {
  name: "Number field",
  render: () => <StatefulNumber mode="number" initial={2.5} />,
};

export const RateField: Story = {
  render: () => <StatefulNumber mode="rate" initial={50} />,
};

export const Coordinates: Story = {
  render: () => (
    <SettingRow label="Frontlight coordinates">
      <CoordinatesField
        label="Frontlight coordinates"
        value={{ latitude: 52.3676, longitude: 4.9041 }}
        disabled={false}
        onUpdate={() => undefined}
      />
    </SettingRow>
  ),
};

export const CoordinatesUnset: Story = {
  render: () => (
    <SettingRow label="Frontlight coordinates">
      <CoordinatesField
        label="Frontlight coordinates"
        value={undefined}
        disabled={false}
        onUpdate={() => undefined}
      />
    </SettingRow>
  ),
};

export const FillColor: Story = {
  render: () => (
    <SettingRow label="Fill color">
      <FillColorControl
        label="Fill color"
        value="#ffffff"
        disabled={false}
        onUpdate={() => undefined}
      />
    </SettingRow>
  ),
};

function StatefulChecks({ initial }: { initial: Extension[] }) {
  const [selected, setSelected] = useState(initial);
  return (
    <ExtensionChecks
      label="Metadata kinds"
      selected={selected}
      disabled={false}
      onUpdate={setSelected}
    />
  );
}

export const ExtensionChecksStory: Story = {
  name: "Extension checks",
  render: () => (
    <StatefulChecks initial={["EXTENSION_EPUB", "EXTENSION_PDF"]} />
  ),
};

export const IntermissionImageStory: Story = {
  render: () => {
    const image: IntermissionImage = {
      kind: "path",
      path: "/mnt/onboard/.adds/cadmus/share.png",
    };
    return (
      <IntermissionImageControl
        label="Share intermission"
        image={image}
        options={builtinOptions}
        disabled={false}
        onListDirectory={mockListDirectory}
        onUpdate={() => undefined}
      />
    );
  },
};

const library: Library = {
  name: "Books",
  path: "/mnt/onboard/books",
  finished: "LIBRARY_FINISHED_ACTION_INHERIT",
};

export const LibraryPanelStory: Story = {
  name: "Library panel",
  render: () => (
    <LibraryPanel
      library={library}
      finishedOptions={finishedOptions}
      disabled={false}
      removalAllowed
      removalHint="Selected and only libraries cannot be removed"
      onListDirectory={mockListDirectory}
      onUpdate={() => undefined}
      onRemove={() => undefined}
    />
  ),
};

function StatefulOverrides({ initial }: { initial: RefreshRateOverride[] }) {
  const [overrides, setOverrides] = useState(initial);
  return (
    <RefreshRateOverrides
      overrides={overrides}
      defaults={{ regular: 50, inverted: 10 }}
      disabled={false}
      onSet={(next) =>
        setOverrides((current) => [
          ...current.filter((item) => item.extension !== next.extension),
          next,
        ])
      }
      onRemove={(extension) =>
        setOverrides((current) =>
          current.filter((item) => item.extension !== extension),
        )
      }
    />
  );
}

export const RefreshRateOverridesStory: Story = {
  name: "Refresh rate overrides",
  render: () => (
    <StatefulOverrides
      initial={[{ extension: "EXTENSION_PDF", regular: 40, inverted: 20 }]}
    />
  ),
};

function StatefulChoice() {
  const [value, setValue] = useState<LibraryFinishedAction | "">(
    "LIBRARY_FINISHED_ACTION_NOTIFY",
  );
  return (
    <SettingRow
      label="When a book finishes"
      help={<FinishedHelp inherit={false} />}
    >
      <ChoiceSelect
        label="When a book finishes"
        value={value}
        options={finishedOptions}
        disabled={false}
        placeholder="Choose"
        onUpdate={setValue}
      />
    </SettingRow>
  );
}

export const FinishedChoice: Story = {
  name: "Finished action choice",
  render: () => <StatefulChoice />,
};
