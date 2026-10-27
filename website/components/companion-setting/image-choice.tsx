"use client";

import { useState } from "react";
import { Button } from "@cloudflare/kumo/components/button";
import { Loader } from "@cloudflare/kumo/components/loader";
import { Text } from "@cloudflare/kumo/components/text";
import { useTranslations } from "next-intl";
import { ChoiceSelect } from "@/components/choice-select";
import { DirectoryBrowser } from "@/components/file-browser";
import { useFilePreview } from "@/components/file-browser/preview";
import type { DirectoryListing, SettingChoice } from "@/lib/companion";

const IMAGE_EXTENSIONS = [
  "EXTENSION_PNG",
  "EXTENSION_JPG",
  "EXTENSION_JPEG",
  "EXTENSION_WEBP",
  "EXTENSION_SVG",
];

function isDevicePath(value: string) {
  return value.startsWith("/") || value.includes("/");
}

function parentDir(path: string) {
  const index = path.lastIndexOf("/");
  if (index <= 0) return path.startsWith("/") ? "/" : "";
  return path.slice(0, index);
}

export function ImageChoiceControl({
  label,
  choice,
  disabled,
  onGetFile,
  onListDirectory,
  onUpdate,
}: {
  label: string;
  choice: SettingChoice;
  disabled: boolean;
  onGetFile?: (path: string) => Promise<Blob>;
  onListDirectory?: (
    path: string,
    extensions?: string[],
  ) => Promise<DirectoryListing>;
  onUpdate: (value: string) => void;
}) {
  const t = useTranslations("companion");
  const [open, setOpen] = useState(false);
  const custom = isDevicePath(choice.selected);

  return (
    <div className="flex w-full flex-col items-stretch gap-2 sm:w-auto">
      <div className="flex w-full items-center gap-2">
        <ChoiceSelect
          choice={choice}
          disabled={disabled}
          label={label}
          placeholder={t("choose")}
          onUpdate={onUpdate}
        />
        <Button
          disabled={disabled || !onListDirectory}
          size="sm"
          type="button"
          variant="secondary"
          onClick={() => setOpen(true)}
        >
          {t("browseImage")}
        </Button>
      </div>
      {custom ? (
        <ImagePreview
          key={choice.selected}
          path={choice.selected}
          onGetFile={onGetFile}
        />
      ) : null}
      {open && onListDirectory ? (
        <DirectoryBrowser
          extensions={IMAGE_EXTENSIONS}
          initialPath={custom ? parentDir(choice.selected) : ""}
          listDirectory={onListDirectory}
          mode="file"
          onClose={() => setOpen(false)}
          onGetFile={onGetFile}
          onSelect={(path) => {
            setOpen(false);
            onUpdate(path);
          }}
        />
      ) : null}
    </div>
  );
}

function ImagePreview({
  path,
  onGetFile,
}: {
  path: string;
  onGetFile?: (path: string) => Promise<Blob>;
}) {
  const t = useTranslations("companion");
  const { src, failed, failure } = useFilePreview(path, onGetFile);

  if (!onGetFile || failed) {
    return (
      <div className="flex flex-col gap-1">
        <Text variant="error">{t("previewError")}</Text>
        {failure ? <Text variant="secondary">{failure}</Text> : null}
      </div>
    );
  }
  if (!src) {
    return (
      <div className="flex justify-center py-4">
        <Loader />
      </div>
    );
  }
  return (
    // eslint-disable-next-line @next/next/no-img-element
    <img
      alt={t("preview")}
      className="max-h-40 max-w-full rounded-lg border border-kumo-line object-contain"
      src={src}
    />
  );
}
