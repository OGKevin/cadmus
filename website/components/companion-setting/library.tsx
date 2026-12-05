"use client";

import { Button } from "@cloudflare/kumo/components/button";
import { Text } from "@cloudflare/kumo/components/text";
import { useTranslations } from "next-intl";
import { AutoSaveInput } from "@/components/auto-save-input";
import { ChoiceSelect } from "@/components/choice-select";
import { PathBrowser } from "@/components/file-browser";
import { LabeledField } from "@/components/labeled-field";
import { Panel } from "@/components/panel";
import type {
  DirectoryListing,
  LibraryValue,
  Setting,
  SettingInput,
} from "@/lib/companion";
import { FinishedHelp } from "./finished-help";

export function LibrarySetting({
  setting,
  pending,
  savedTick,
  onListDirectory,
  onUpdate,
}: {
  setting: Extract<Setting, { kind: "library" }>;
  pending: boolean;
  savedTick?: number;
  onListDirectory?: (
    path: string,
    extensions?: string[],
  ) => Promise<DirectoryListing>;
  onUpdate: (value: SettingInput) => void;
}) {
  const t = useTranslations("companion");
  const library = setting.library;
  const disabled = pending;
  const name = library.name || library.path.path;

  function updateLibrary(next: LibraryValue) {
    onUpdate(next);
  }

  return (
    <Panel className="flex flex-col gap-4">
      <div className="flex min-w-0 flex-col gap-1">
        <Text aria-hidden as="span">
          {setting.label}
        </Text>
      </div>
      <LabeledField caption={t("libraryNameField")}>
        <AutoSaveInput
          label={t("libraryName", { name })}
          mode="text"
          disabled={disabled}
          savedLabel={t("saved")}
          savedTick={savedTick}
          value={library.name}
          onUpdate={(name) => updateLibrary({ ...library, name })}
        />
      </LabeledField>
      <LabeledField caption={t("libraryPathField")}>
        <PathBrowser
          disabled={disabled}
          path={library.path.path}
          onListDirectory={onListDirectory}
          browseLabel={t("browseLibrary", { name })}
          onSelect={(path) => updateLibrary({ ...library, path: { path } })}
        />
      </LabeledField>
      <LabeledField
        caption={t("libraryFinishedField")}
        help={<FinishedHelp inherit />}
      >
        <ChoiceSelect
          choice={library.finished}
          disabled={disabled}
          label={t("libraryFinished", { name })}
          placeholder={t("choose")}
          onUpdate={(selected) =>
            updateLibrary({
              ...library,
              finished: { ...library.finished, selected },
            })
          }
        />
      </LabeledField>
      <Button
        disabled={disabled}
        size="sm"
        type="button"
        variant="secondary-destructive"
        aria-label={t("removeLibrary", { name })}
        onClick={() => updateLibrary({ ...library, remove: true })}
      >
        {t("remove")}
      </Button>
    </Panel>
  );
}
