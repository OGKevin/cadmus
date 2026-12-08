"use client";

import { useState } from "react";
import Image from "next/image";
import { Button } from "@cloudflare/kumo/components/button";
import { Loader } from "@cloudflare/kumo/components/loader";
import { Text } from "@cloudflare/kumo/components/text";
import { useTranslations } from "next-intl";
import { ChoiceSelect, type ChoiceOption } from "@/components/choice-select";
import { DirectoryBrowser } from "@/components/file-browser";
import { useFilePreview } from "@/components/file-browser/preview";
import type {
  BuiltinImage,
  DirectoryListing,
  Extension,
  IntermissionImage,
} from "@/lib/companion";

const IMAGE_EXTENSIONS: Extension[] = [
  "EXTENSION_PNG",
  "EXTENSION_JPG",
  "EXTENSION_JPEG",
  "EXTENSION_WEBP",
  "EXTENSION_SVG",
];

function parentDir(path: string) {
  const index = path.lastIndexOf("/");
  if (index <= 0) return path.startsWith("/") ? "/" : "";
  return path.slice(0, index);
}

/**
 * Picks an intermission image: one of the device's built-in images, or a file
 * browsed from the device. Custom paths are previewed below the picker.
 */
export function IntermissionImageControl({
  label,
  image,
  options,
  disabled,
  onGetFile,
  onListDirectory,
  onUpdate,
}: {
  label: string;
  image: IntermissionImage;
  options: ChoiceOption<BuiltinImage>[];
  disabled: boolean;
  onGetFile?: (path: string) => Promise<Blob>;
  onListDirectory?: (
    path: string,
    extensions?: string[],
  ) => Promise<DirectoryListing>;
  onUpdate: (image: IntermissionImage) => void;
}) {
  const t = useTranslations("companion");
  const [open, setOpen] = useState(false);
  const custom = image.kind === "path" ? image.path : null;

  return (
    <div className="flex w-full flex-col items-stretch gap-2 sm:w-auto">
      <div className="flex w-full items-center gap-2">
        <ChoiceSelect
          disabled={disabled}
          label={label}
          options={options}
          placeholder={custom ?? t("choose")}
          value={image.kind === "builtin" ? image.builtin : ""}
          onUpdate={(id) => {
            const picked = options.find((option) => option.id === id);
            if (picked) onUpdate({ kind: "builtin", builtin: picked.id });
          }}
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
        <ImagePreview key={custom} path={custom} onGetFile={onGetFile} />
      ) : null}
      {open && onListDirectory ? (
        <DirectoryBrowser
          extensions={IMAGE_EXTENSIONS}
          initialPath={custom ? parentDir(custom) : ""}
          listDirectory={onListDirectory}
          mode="file"
          onClose={() => setOpen(false)}
          onGetFile={onGetFile}
          onSelect={(path) => {
            setOpen(false);
            onUpdate({ kind: "path", path });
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
    <div className="relative h-40 w-full overflow-hidden rounded-lg border border-kumo-line">
      <Image
        alt={t("preview")}
        className="object-contain"
        fill
        sizes="100vw"
        src={src}
        unoptimized
      />
    </div>
  );
}
