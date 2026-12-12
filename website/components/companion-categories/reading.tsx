"use client";

import { useState } from "react";
import { Button } from "@cloudflare/kumo/components/button";
import { Text } from "@cloudflare/kumo/components/text";
import { useTranslations } from "next-intl";
import { ChoiceSelect, type ChoiceOption } from "@/components/choice-select";
import { SettingRow } from "@/components/companion-setting";
import { ExtensionChecks } from "@/components/companion-setting/checks";
import { FillColorControl } from "@/components/companion-setting/fill-color";
import { IntermissionImageControl } from "@/components/companion-setting/image-choice";
import { LibraryPanel } from "@/components/companion-setting/library";
import { RefreshRateOverrides } from "@/components/companion-setting/refresh-rate";
import { NumberField } from "@/components/companion-setting/number";
import { DirectoryBrowser } from "@/components/file-browser";
import {
  addLibrary,
  removeLibrary,
  removeRefreshRateOverride,
  setIntermissionImage,
  setRefreshRateOverride,
  updateLibrary,
  type BuiltinImage,
  type FinishedAction,
  type IntermissionImage,
  type IntermissionKind,
  type LibraryFinishedAction,
} from "@/lib/companion";
import type { SectionProps } from "./types";

function useFinishedActions(): ChoiceOption<FinishedAction>[] {
  const t = useTranslations("companion");
  return [
    { id: "FINISHED_ACTION_NOTIFY", label: t("options.finished.notify") },
    { id: "FINISHED_ACTION_CLOSE", label: t("options.finished.close") },
    { id: "FINISHED_ACTION_GO_TO_NEXT", label: t("options.finished.goToNext") },
  ];
}

export function ReaderPage({
  settings,
  busy,
  onPatch,
  onRequest,
}: SectionProps) {
  const t = useTranslations("companion");
  const { reader, available } = settings;
  const finishedActions = useFinishedActions();
  const overridesKey = "reader.refreshRateOverrides";

  return (
    <div className="flex flex-col gap-4">
      <SettingRow label={t("labels.fontFamily")}>
        <ChoiceSelect
          label={t("labels.fontFamily")}
          value={reader.fontFamily}
          options={available.fontFamilies.map((id) => ({ id, label: id }))}
          disabled={busy("reader.fontFamily")}
          placeholder={t("choose")}
          onUpdate={(fontFamily) =>
            onPatch("reader.fontFamily", { reader: { fontFamily } })
          }
        />
      </SettingRow>
      <SettingRow label={t("labels.endOfBookAction")}>
        <ChoiceSelect
          label={t("labels.endOfBookAction")}
          value={reader.finished}
          options={finishedActions}
          disabled={busy("reader.finished")}
          placeholder={t("choose")}
          onUpdate={(finished) =>
            onPatch("reader.finished", { reader: { finished } })
          }
        />
      </SettingRow>
      <ExtensionChecks
        label={t("labels.ditheredFileTypes")}
        selected={reader.ditheredKinds}
        disabled={busy("reader.ditheredKinds")}
        onUpdate={(ditheredKinds) =>
          onPatch("reader.ditheredKinds", { reader: { ditheredKinds } })
        }
      />
      <SettingRow label={t("labels.refreshRateRegular")}>
        <NumberField
          label={t("labels.refreshRateRegular")}
          mode="rate"
          value={reader.refreshRateRegular}
          disabled={busy("reader.refreshRateRegular")}
          onUpdate={(refreshRateRegular) =>
            onPatch("reader.refreshRateRegular", {
              reader: { refreshRateRegular },
            })
          }
        />
      </SettingRow>
      <SettingRow label={t("labels.refreshRateInverted")}>
        <NumberField
          label={t("labels.refreshRateInverted")}
          mode="rate"
          value={reader.refreshRateInverted}
          disabled={busy("reader.refreshRateInverted")}
          onUpdate={(refreshRateInverted) =>
            onPatch("reader.refreshRateInverted", {
              reader: { refreshRateInverted },
            })
          }
        />
      </SettingRow>
      <RefreshRateOverrides
        overrides={reader.refreshRateOverrides}
        defaults={{
          regular: reader.refreshRateRegular,
          inverted: reader.refreshRateInverted,
        }}
        disabled={busy(overridesKey)}
        onSet={(override) =>
          onRequest(overridesKey, (token) =>
            setRefreshRateOverride(token, override),
          )
        }
        onRemove={(extension) =>
          onRequest(overridesKey, (token) =>
            removeRefreshRateOverride(token, extension),
          )
        }
      />
    </div>
  );
}

export function LibrariesPage({
  settings,
  busy,
  onRequest,
  onListDirectory,
}: SectionProps) {
  const t = useTranslations("companion");
  const [adding, setAdding] = useState(false);
  const finishedOptions: ChoiceOption<LibraryFinishedAction>[] = [
    {
      id: "LIBRARY_FINISHED_ACTION_INHERIT",
      label: t("options.libraryFinished.inherit"),
    },
    {
      id: "LIBRARY_FINISHED_ACTION_NOTIFY",
      label: t("options.finished.notify"),
    },
    {
      id: "LIBRARY_FINISHED_ACTION_CLOSE",
      label: t("options.finished.close"),
    },
    {
      id: "LIBRARY_FINISHED_ACTION_GO_TO_NEXT",
      label: t("options.finished.goToNext"),
    },
  ];
  const librariesBusy = busy("libraries");

  return (
    <div className="flex flex-col gap-4">
      {settings.libraries.length === 0 && (
        <Text variant="secondary">{t("empty")}</Text>
      )}
      {settings.libraries.map((library, index) => (
        <LibraryPanel
          key={`${index}:${library.path}`}
          library={library}
          finishedOptions={finishedOptions}
          disabled={librariesBusy}
          removalAllowed={
            settings.libraries.length > 1 && index !== settings.selectedLibrary
          }
          removalHint={t("cannotRemoveLibrary")}
          onListDirectory={onListDirectory}
          onUpdate={(update) =>
            onRequest("libraries", (token) =>
              updateLibrary(token, { index, pathKey: library.path }, update),
            )
          }
          onRemove={() =>
            onRequest("libraries", (token) =>
              removeLibrary(token, { index, pathKey: library.path }),
            )
          }
        />
      ))}
      {adding && onListDirectory && (
        <DirectoryBrowser
          listDirectory={onListDirectory}
          onClose={() => setAdding(false)}
          onSelect={(path) => {
            setAdding(false);
            onRequest("libraries", (token) =>
              addLibrary(token, { name: "", path }),
            );
          }}
        />
      )}
      <Button
        disabled={librariesBusy || !onListDirectory}
        type="button"
        variant="primary"
        onClick={() => setAdding(true)}
      >
        {t("addLibrary")}
      </Button>
    </div>
  );
}

export function IntermissionsPage({
  settings,
  busy,
  onPatch,
  onRequest,
  onListDirectory,
  onGetFile,
}: SectionProps) {
  const t = useTranslations("companion");
  const { intermissions } = settings;
  const images: ChoiceOption<BuiltinImage>[] = [
    { id: "BUILTIN_IMAGE_LOGO", label: t("options.builtinImage.logo") },
    { id: "BUILTIN_IMAGE_COVER", label: t("options.builtinImage.cover") },
    { id: "BUILTIN_IMAGE_BLANK", label: t("options.builtinImage.blank") },
    {
      id: "BUILTIN_IMAGE_BLANK_INVERTED",
      label: t("options.builtinImage.blankInverted"),
    },
  ];
  // The calendar needs a date to render, which only the suspend screen has.
  const suspendImages: ChoiceOption<BuiltinImage>[] = [
    ...images,
    { id: "BUILTIN_IMAGE_CALENDAR", label: t("options.builtinImage.calendar") },
  ];

  const setImage = (kind: IntermissionKind, image: IntermissionImage) =>
    onRequest(`intermissions.${kind}`, (token) =>
      setIntermissionImage(token, kind, image),
    );

  return (
    <div className="flex flex-col gap-4">
      <IntermissionImageControl
        label={t("labels.suspendScreen")}
        image={intermissions.suspend}
        options={suspendImages}
        disabled={busy("intermissions.INTERMISSION_KIND_SUSPEND")}
        onGetFile={onGetFile}
        onListDirectory={onListDirectory}
        onUpdate={(image) => setImage("INTERMISSION_KIND_SUSPEND", image)}
      />
      <IntermissionImageControl
        label={t("labels.powerOffScreen")}
        image={intermissions.powerOff}
        options={images}
        disabled={busy("intermissions.INTERMISSION_KIND_POWER_OFF")}
        onGetFile={onGetFile}
        onListDirectory={onListDirectory}
        onUpdate={(image) => setImage("INTERMISSION_KIND_POWER_OFF", image)}
      />
      <IntermissionImageControl
        label={t("labels.shareScreen")}
        image={intermissions.share}
        options={images}
        disabled={busy("intermissions.INTERMISSION_KIND_SHARE")}
        onGetFile={onGetFile}
        onListDirectory={onListDirectory}
        onUpdate={(image) => setImage("INTERMISSION_KIND_SHARE", image)}
      />
      <FillColorControl
        label={t("labels.fillColor")}
        value={intermissions.fillColor}
        disabled={busy("intermissions.fillColor")}
        onUpdate={(fillColor) =>
          onPatch("intermissions.fillColor", { intermissions: { fillColor } })
        }
      />
    </div>
  );
}
