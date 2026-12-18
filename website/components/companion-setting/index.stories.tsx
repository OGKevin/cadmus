import { useState } from "react";
import type { Meta, StoryObj } from "@storybook/nextjs-vite";
import { ChoiceSelect, type ChoiceOption } from "@/components/choice-select";
import { mockListDirectory } from "@/components/companion-categories/fixture";
import { mockGetFile } from "@/components/file-browser/fixtures";
import {
  type BuiltinImage,
  type Coordinates as CoordinatesValue,
  type Extension,
  type IntermissionImage,
  type Library,
  type LibraryFinishedAction,
  type RefreshRateOverride,
} from "@/lib/companion";
import { inDialog, replaceText, settle } from "@/lib/story-test";
import {
  expect,
  fireEvent,
  fn,
  screen,
  userEvent,
  waitFor,
  within,
} from "storybook/test";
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
  title: "Companion/Settings/Controls",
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
  tags: ["visual"],
  render: () => <StatefulToggle initial disabled={false} />,
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const toggle = canvas.getByRole("switch", { name: "Sleep cover" });
    await expect(toggle).toBeChecked();
    await userEvent.click(toggle);
    await expect(toggle).not.toBeChecked();
    await userEvent.click(toggle);
    await expect(toggle).toBeChecked();
    toggle.focus();
    await userEvent.keyboard(" ");
    await expect(toggle).not.toBeChecked();
    await settle();
  },
};

export const ToggleDisabled: Story = {
  tags: ["visual"],
  render: () => <StatefulToggle initial={false} disabled />,
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const toggle = canvas.getByRole("switch", { name: "Sleep cover" });
    await expect(toggle).toBeDisabled();
    await expect(toggle).not.toBeChecked();
    await userEvent.click(toggle);
    await expect(toggle).not.toBeChecked();
    await userEvent.keyboard(" ");
    await expect(toggle).not.toBeChecked();
    await settle();
  },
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
  tags: ["visual"],
  render: () => <StatefulNumber mode="integer" initial={3} />,
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const input = canvas.getByRole("textbox", {
      name: "Auto power off (hours)",
    });
    await expect(input).toHaveValue("3");
    await userEvent.clear(input);
    await userEvent.type(input, "abc");
    await expect(input).toHaveValue("");
    await userEvent.type(input, "5");
    await expect(input).toHaveValue("5");
    await userEvent.tab();
    await waitFor(() => expect(canvas.getByText("Saved")).toBeInTheDocument());
    await expect(input).toHaveValue("5");
    await userEvent.clear(input);
    await userEvent.tab();
    await expect(input).toHaveValue("5");
    await settle();
  },
};

export const NumberFieldStory: Story = {
  name: "Number field",
  tags: ["visual"],
  render: () => <StatefulNumber mode="number" initial={2.5} />,
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const input = canvas.getByRole("textbox", {
      name: "Auto power off (hours)",
    });
    await expect(input).toHaveValue("2.5");
    await replaceText(input, "3.x75");
    await expect(input).toHaveValue("3.75");
    await userEvent.tab();
    await waitFor(() => expect(canvas.getByText("Saved")).toBeInTheDocument());
    await expect(input).toHaveValue("3.75");
    await replaceText(input, "1..2");
    await expect(input).toHaveValue("1.2");
    await userEvent.clear(input);
    await userEvent.tab();
    await expect(input).toHaveValue("3.75");
    await settle();
  },
};

export const RateField: Story = {
  tags: ["visual"],
  render: () => <StatefulNumber mode="rate" initial={50} />,
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const input = canvas.getByRole("textbox", {
      name: "Auto power off (hours)",
    });
    await expect(input).toHaveValue("50");
    await replaceText(input, "60");
    await expect(input).toHaveValue("60");
    await userEvent.tab();
    await waitFor(() => expect(canvas.getByText("Saved")).toBeInTheDocument());
    await expect(input).toHaveValue("60");
    await replaceText(input, "300");
    await expect(input).toHaveValue("30");
    await userEvent.clear(input);
    await userEvent.tab();
    await expect(input).toHaveValue("60");
    await settle();
  },
};

function StatefulCoordinates({
  initial,
}: {
  initial: CoordinatesValue | undefined;
}) {
  const [value, setValue] = useState(initial);
  return (
    <SettingRow label="Frontlight coordinates">
      <CoordinatesField
        label="Frontlight coordinates"
        value={value}
        disabled={false}
        onUpdate={(next) => setValue(next ?? undefined)}
      />
    </SettingRow>
  );
}

export const Coordinates: Story = {
  tags: ["visual"],
  render: () => (
    <StatefulCoordinates initial={{ latitude: 52.3676, longitude: 4.9041 }} />
  ),
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const input = canvas.getByRole("textbox", {
      name: "Frontlight coordinates",
    });
    await expect(input).toHaveValue("52.3676, 4.9041");
    await expect(
      canvas.getByRole("button", { name: "Pick on map" }),
    ).toBeEnabled();
    await replaceText(input, "10.00, 20.00");
    await expect(input).toHaveValue("10.00, 20.00");
    await userEvent.tab();
    await waitFor(() => expect(canvas.getByText("Saved")).toBeInTheDocument());
    await waitFor(() => expect(input).toHaveValue("10.0000, 20.0000"));
    await replaceText(input, "10,");
    await expect(input).toHaveValue("10,");
    await userEvent.tab();
    await expect(input).toHaveValue("10.0000, 20.0000");
    await settle();
  },
};

export const CoordinatesUnset: Story = {
  tags: ["visual"],
  render: () => <StatefulCoordinates initial={undefined} />,
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const input = canvas.getByRole("textbox", {
      name: "Frontlight coordinates",
    });
    await expect(input).toHaveValue("");
    await expect(
      canvas.getByRole("button", { name: "Pick on map" }),
    ).toBeEnabled();
    await replaceText(input, "48.8566, 2.3522");
    await userEvent.tab();
    await waitFor(() => expect(canvas.getByText("Saved")).toBeInTheDocument());
    await waitFor(() => expect(input).toHaveValue("48.8566, 2.3522"));
    await settle();
  },
};

const onFillUpdate = fn();

function StatefulFillColor() {
  const [value, setValue] = useState("#ffffff");
  return (
    <SettingRow label="Fill color">
      <FillColorControl
        label="Fill color"
        value={value}
        disabled={false}
        onUpdate={(next) => {
          onFillUpdate(next);
          setValue(next);
        }}
      />
    </SettingRow>
  );
}

export const FillColor: Story = {
  tags: ["visual"],
  render: () => <StatefulFillColor />,
  play: async ({ canvasElement }) => {
    onFillUpdate.mockClear();
    const canvas = within(canvasElement);
    const input = canvas.getByLabelText("Fill color");
    await expect(input).toHaveValue("#ffffff");
    fireEvent.change(input, { target: { value: "#000000" } });
    await waitFor(() => expect(onFillUpdate).toHaveBeenCalledWith("#000000"), {
      timeout: 2000,
    });
    await waitFor(() => expect(input).toHaveValue("#000000"));
    await settle();
  },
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
  tags: ["visual"],
  render: () => (
    <StatefulChecks initial={["EXTENSION_EPUB", "EXTENSION_PDF"]} />
  ),
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const labels = [
      "CBR",
      "CBZ",
      "DJVU",
      "EPUB",
      "FB2",
      "HTML",
      "JPEG",
      "JPG",
      "MOBI",
      "OXPS",
      "PDF",
      "PNG",
      "SVG",
      "TXT",
      "WEBP",
      "XPS",
    ];
    await expect(canvas.getAllByRole("switch")).toHaveLength(labels.length);
    for (const label of labels) {
      await expect(
        canvas.getByRole("switch", { name: label }),
      ).toBeInTheDocument();
    }
    const epub = canvas.getByRole("switch", { name: "EPUB" });
    const pdf = canvas.getByRole("switch", { name: "PDF" });
    const cbr = canvas.getByRole("switch", { name: "CBR" });
    await expect(epub).toBeChecked();
    await expect(pdf).toBeChecked();
    await expect(cbr).not.toBeChecked();
    await userEvent.click(epub);
    await expect(epub).not.toBeChecked();
    await expect(pdf).toBeChecked();
    await userEvent.click(epub);
    await expect(epub).toBeChecked();
    await settle();
  },
};

const onIntermissionUpdate = fn();

async function expectImageLoaded(element: HTMLElement) {
  const image = element as HTMLImageElement;
  await waitFor(() =>
    expect(image.complete && image.naturalWidth > 0).toBe(true),
  );
}

function StatefulIntermission() {
  const [image, setImage] = useState<IntermissionImage>({
    kind: "path",
    path: "/mnt/onboard/.adds/cadmus/share.png",
  });
  return (
    <IntermissionImageControl
      label="Share intermission"
      image={image}
      options={builtinOptions}
      disabled={false}
      onGetFile={mockGetFile}
      onListDirectory={mockListDirectory}
      onUpdate={(next) => {
        onIntermissionUpdate(next);
        setImage(next);
      }}
    />
  );
}

export const IntermissionImageStory: Story = {
  tags: ["visual"],
  render: () => <StatefulIntermission />,
  play: async ({ canvasElement }) => {
    onIntermissionUpdate.mockClear();
    const canvas = within(canvasElement);
    const preview = await canvas.findByRole("img", { name: "Preview" });
    await expectImageLoaded(preview);
    await expect(canvas.queryByText("Could not load this image.")).toBeNull();
    const trigger = canvas.getByRole("combobox", {
      name: "Share intermission",
    });
    await expect(trigger).toHaveTextContent(
      "/mnt/onboard/.adds/cadmus/share.png",
    );

    await userEvent.click(canvas.getByRole("button", { name: "Choose image" }));
    const dialog = await inDialog();
    await expect(await dialog.findByText("No images here.")).toBeVisible();
    await userEvent.click(dialog.getByRole("button", { name: "/mnt/onboard" }));
    await userEvent.click(
      await dialog.findByRole("button", { name: "share.png" }),
    );
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    await expect(onIntermissionUpdate).toHaveBeenCalledTimes(1);
    await expect(onIntermissionUpdate).toHaveBeenCalledWith({
      kind: "path",
      path: "/mnt/onboard/share.png",
    });
    const updatedPreview = await canvas.findByRole("img", { name: "Preview" });
    await expectImageLoaded(updatedPreview);

    await userEvent.click(trigger);
    const listbox = await screen.findByRole("listbox");
    await userEvent.click(
      within(listbox).getByRole("option", { name: "Logo" }),
    );
    await waitFor(() => expect(screen.queryByRole("listbox")).toBeNull());
    await expect(onIntermissionUpdate).toHaveBeenCalledTimes(2);
    await expect(onIntermissionUpdate).toHaveBeenLastCalledWith({
      kind: "builtin",
      builtin: "BUILTIN_IMAGE_LOGO",
    });
    await expect(canvas.queryByRole("img", { name: "Preview" })).toBeNull();

    await userEvent.click(canvas.getByRole("button", { name: "Choose image" }));
    const secondDialog = await inDialog();
    await userEvent.click(
      await secondDialog.findByRole("button", { name: "share.png" }),
    );
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    const restoredPreview = await canvas.findByRole("img", {
      name: "Preview",
    });
    await expectImageLoaded(restoredPreview);
    await expect(onIntermissionUpdate).toHaveBeenCalledTimes(3);
    await settle();
  },
};

function StatefulBuiltinIntermission() {
  const [image, setImage] = useState<IntermissionImage>({
    kind: "builtin",
    builtin: "BUILTIN_IMAGE_LOGO",
  });
  return (
    <IntermissionImageControl
      label="Share intermission"
      image={image}
      options={builtinOptions}
      disabled={false}
      onGetFile={mockGetFile}
      onListDirectory={mockListDirectory}
      onUpdate={setImage}
    />
  );
}

export const IntermissionBuiltin: Story = {
  name: "Intermission builtin image",
  tags: ["visual"],
  render: () => <StatefulBuiltinIntermission />,
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const trigger = canvas.getByRole("combobox", {
      name: "Share intermission",
    });
    await expect(trigger).toHaveTextContent("Logo");
    await expect(canvas.queryByRole("img", { name: "Preview" })).toBeNull();

    await userEvent.click(trigger);
    const listbox = await screen.findByRole("listbox");
    await userEvent.click(
      within(listbox).getByRole("option", { name: "Cover" }),
    );
    await waitFor(() => expect(screen.queryByRole("listbox")).toBeNull());
    await expect(trigger).toHaveTextContent("Cover");

    await userEvent.click(canvas.getByRole("button", { name: "Choose image" }));
    const dialog = await inDialog();
    await userEvent.click(
      await dialog.findByRole("button", { name: "share.png" }),
    );
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    const preview = await canvas.findByRole("img", { name: "Preview" });
    await expectImageLoaded(preview);
    await settle();
  },
};

const onLibraryUpdate = fn();
const onLibraryRemove = fn();

function StatefulLibrary() {
  const [library, setLibrary] = useState<Library>({
    name: "Books",
    path: "/mnt/onboard/books",
    finished: "LIBRARY_FINISHED_ACTION_INHERIT",
  });
  return (
    <LibraryPanel
      library={library}
      finishedOptions={finishedOptions}
      disabled={false}
      removalAllowed
      removalHint="Selected and only libraries cannot be removed"
      onListDirectory={mockListDirectory}
      onUpdate={(update) => {
        onLibraryUpdate(update);
        setLibrary((current) => ({ ...current, ...update }));
      }}
      onRemove={onLibraryRemove}
    />
  );
}

export const LibraryPanelStory: Story = {
  name: "Library panel",
  tags: ["visual"],
  render: () => <StatefulLibrary />,
  play: async ({ canvasElement }) => {
    onLibraryUpdate.mockClear();
    onLibraryRemove.mockClear();
    const canvas = within(canvasElement);
    await expect(canvas.getByText("/mnt/onboard/books")).toBeVisible();
    const nameInput = canvas.getByRole("textbox", { name: "Name of Books" });
    await expect(nameInput).toHaveValue("Books");
    const finishedTrigger = canvas.getByRole("combobox", {
      name: "Finished action for Books",
    });
    await expect(finishedTrigger).toHaveTextContent("Inherit");

    await userEvent.click(
      canvas.getByRole("button", { name: "Browse for Books" }),
    );
    const dialog = await inDialog();
    await expect(await dialog.findByText("No folders here.")).toBeVisible();
    const selectFolder = dialog.getByRole("button", {
      name: "Select this folder",
    });
    await waitFor(() => expect(selectFolder).toBeEnabled());
    await userEvent.click(selectFolder);
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    await expect(onLibraryUpdate).toHaveBeenCalledWith({
      path: "/mnt/onboard/books",
    });

    await userEvent.click(finishedTrigger);
    const listbox = await screen.findByRole("listbox");
    await userEvent.click(
      within(listbox).getByRole("option", { name: "Notify" }),
    );
    await waitFor(() => expect(screen.queryByRole("listbox")).toBeNull());
    await expect(finishedTrigger).toHaveTextContent("Notify");
    await expect(onLibraryUpdate).toHaveBeenCalledWith({
      finished: "LIBRARY_FINISHED_ACTION_NOTIFY",
    });

    await replaceText(nameInput, "Fiction");
    await userEvent.tab();
    await waitFor(() => expect(canvas.getByText("Saved")).toBeInTheDocument());
    await expect(onLibraryUpdate).toHaveBeenCalledWith({ name: "Fiction" });
    await waitFor(() =>
      expect(
        canvas.getByRole("textbox", { name: "Name of Fiction" }),
      ).toHaveValue("Fiction"),
    );
    await expect(onLibraryUpdate).toHaveBeenCalledTimes(3);

    const remove = canvas.getByRole("button", { name: "Remove Fiction" });
    await expect(remove).toBeEnabled();
    remove.focus();
    await waitFor(() =>
      expect(
        screen.getByText("Selected and only libraries cannot be removed"),
      ).toBeVisible(),
    );
    await userEvent.keyboard("{Escape}");
    await waitFor(() =>
      expect(
        screen.queryByText("Selected and only libraries cannot be removed"),
      ).toBeNull(),
    );
    await userEvent.click(remove);
    await expect(onLibraryRemove).toHaveBeenCalledOnce();
    await settle();
  },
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
  tags: ["visual"],
  render: () => (
    <StatefulOverrides
      initial={[{ extension: "EXTENSION_PDF", regular: 40, inverted: 20 }]}
    />
  ),
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const regular = canvas.getByRole("textbox", {
      name: "PDF regular refresh rate (0 = never)",
    });
    await expect(regular).toHaveValue("40");
    await expect(
      canvas.getByRole("textbox", {
        name: "PDF inverted refresh rate (0 = never)",
      }),
    ).toHaveValue("20");

    await replaceText(regular, "30");
    await userEvent.tab();
    await waitFor(() => expect(canvas.getByText("Saved")).toBeInTheDocument());
    await expect(regular).toHaveValue("30");

    const add = canvas.getByRole("combobox", { name: "Add file type" });
    await userEvent.click(add);
    let listbox = await screen.findByRole("listbox");
    await expect(
      within(listbox).queryByRole("option", { name: "PDF" }),
    ).toBeNull();
    await expect(
      within(listbox).getByRole("option", { name: "EPUB" }),
    ).toBeVisible();
    await userEvent.click(
      within(listbox).getByRole("option", { name: "EPUB" }),
    );
    await waitFor(() => expect(screen.queryByRole("listbox")).toBeNull());
    await expect(
      canvas.getByRole("textbox", {
        name: "EPUB regular refresh rate (0 = never)",
      }),
    ).toHaveValue("50");
    await expect(
      canvas.getByRole("textbox", {
        name: "EPUB inverted refresh rate (0 = never)",
      }),
    ).toHaveValue("10");

    await userEvent.click(
      canvas.getByRole("button", {
        name: "Remove the PDF refresh rate override",
      }),
    );
    await waitFor(() =>
      expect(
        canvas.queryByRole("textbox", {
          name: "PDF regular refresh rate (0 = never)",
        }),
      ).toBeNull(),
    );
    await userEvent.click(
      canvas.getByRole("button", {
        name: "Remove the EPUB refresh rate override",
      }),
    );
    await waitFor(() =>
      expect(
        canvas.queryByRole("textbox", {
          name: "EPUB regular refresh rate (0 = never)",
        }),
      ).toBeNull(),
    );

    await userEvent.click(add);
    listbox = await screen.findByRole("listbox");
    await expect(
      within(listbox).getByRole("option", { name: "PDF" }),
    ).toBeVisible();
    await userEvent.keyboard("{Escape}");
    await waitFor(() => expect(screen.queryByRole("listbox")).toBeNull());
    await settle();
  },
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
  tags: ["visual"],
  render: () => <StatefulChoice />,
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const trigger = canvas.getByRole("combobox", {
      name: "When a book finishes",
    });
    await expect(trigger).toHaveTextContent("Notify");

    await userEvent.click(trigger);
    const listbox = await screen.findByRole("listbox");
    await userEvent.click(
      within(listbox).getByRole("option", { name: "Close" }),
    );
    await waitFor(() => expect(screen.queryByRole("listbox")).toBeNull());
    await expect(trigger).toHaveTextContent("Close");

    const help = canvas.getByRole("button", { name: "More information" });
    help.focus();
    await waitFor(() =>
      expect(
        screen.getByText("What happens when you turn past the last page."),
      ).toBeVisible(),
    );
    await expect(
      screen.getByText("Notify: show a message and stay on the last page."),
    ).toBeVisible();
    await expect(
      screen.getByText("Close: return to the library."),
    ).toBeVisible();
    await expect(
      screen.getByText("Go to Next: open the next book in this library."),
    ).toBeVisible();
    await expect(
      screen.queryByText(
        "Default: use the global end-of-book action from the reader settings.",
      ),
    ).toBeNull();
    await userEvent.keyboard("{Escape}");
    await waitFor(() =>
      expect(
        screen.queryByText("What happens when you turn past the last page."),
      ).toBeNull(),
    );
    await settle();
  },
};
