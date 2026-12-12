"use client";

import { Button } from "@cloudflare/kumo/components/button";
import { useTranslations } from "next-intl";
import { AutoSaveInput } from "@/components/auto-save-input";
import { ChoiceSelect, type ChoiceOption } from "@/components/choice-select";
import { PathBrowser } from "@/components/file-browser";
import { LabeledField } from "@/components/labeled-field";
import { Panel } from "@/components/panel";
import type {
  DirectoryListing,
  Library,
  LibraryFinishedAction,
  LibraryUpdate,
} from "@/lib/companion";
import { FinishedHelp } from "./finished-help";

export function LibraryPanel({
  library,
  finishedOptions,
  disabled,
  removalAllowed,
  removalHint,
  onListDirectory,
  onUpdate,
  onRemove,
}: {
  library: Library;
  finishedOptions: ChoiceOption<LibraryFinishedAction>[];
  disabled: boolean;
  removalAllowed: boolean;
  removalHint: string;
  onListDirectory?: (
    path: string,
    extensions?: string[],
  ) => Promise<DirectoryListing>;
  onUpdate: (update: LibraryUpdate) => void;
  onRemove: () => void;
}) {
  const t = useTranslations("companion");
  const name = library.name || library.path;

  return (
    <Panel className="flex flex-col gap-4">
      <LabeledField caption={t("libraryNameField")}>
        <AutoSaveInput
          label={t("libraryName", { name })}
          mode="text"
          disabled={disabled}
          savedLabel={t("saved")}
          value={library.name}
          onUpdate={(next) => onUpdate({ name: next })}
        />
      </LabeledField>
      <LabeledField caption={t("libraryPathField")}>
        <PathBrowser
          disabled={disabled}
          path={library.path}
          onListDirectory={onListDirectory}
          browseLabel={t("browseLibrary", { name })}
          onSelect={(path) => onUpdate({ path })}
        />
      </LabeledField>
      <LabeledField
        caption={t("libraryFinishedField")}
        help={<FinishedHelp inherit />}
      >
        <ChoiceSelect
          disabled={disabled}
          label={t("libraryFinished", { name })}
          options={finishedOptions}
          placeholder={t("choose")}
          value={library.finished}
          onUpdate={(finished) => onUpdate({ finished })}
        />
      </LabeledField>
      <Button
        aria-label={t("removeLibrary", { name })}
        disabled={disabled || !removalAllowed}
        title={removalHint}
        size="sm"
        type="button"
        variant="secondary-destructive"
        onClick={onRemove}
      >
        {t("remove")}
      </Button>
    </Panel>
  );
}
