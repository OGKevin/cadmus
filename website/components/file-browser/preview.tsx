"use client";

import { useEffect, useState } from "react";
import { ImageIcon } from "@phosphor-icons/react";
import { Text } from "@cloudflare/kumo/components/text";
import { useTranslations } from "next-intl";
import { classifyCompanionFailure } from "@/lib/companion";

export function useFilePreview(
  path: string,
  onGetFile?: (path: string) => Promise<Blob>,
) {
  const [src, setSrc] = useState<string | null>(null);
  const [failure, setFailure] = useState<string | null>(null);

  useEffect(() => {
    if (!onGetFile) return;
    let cancelled = false;
    let objectUrl: string | undefined;
    onGetFile(path)
      .then((blob) => {
        const url = URL.createObjectURL(blob);
        if (cancelled) {
          URL.revokeObjectURL(url);
          return;
        }
        objectUrl = url;
        setSrc(url);
      })
      .catch((error: unknown) => {
        if (cancelled) return;
        const outcome = classifyCompanionFailure(error);
        if (outcome.kind === "visible") setFailure(outcome.message);
      });
    return () => {
      cancelled = true;
      if (objectUrl) URL.revokeObjectURL(objectUrl);
    };
  }, [onGetFile, path]);

  return {
    src: onGetFile ? src : null,
    failure,
    failed: !onGetFile || failure !== null,
  };
}

export function FileThumb({
  path,
  onGetFile,
}: {
  path: string;
  onGetFile?: (path: string) => Promise<Blob>;
}) {
  const t = useTranslations("companion");
  const { src, failure } = useFilePreview(path, onGetFile);
  if (!src || failure !== null) {
    return (
      <span
        className="flex h-24 items-center justify-center"
        title={failure ?? undefined}
      >
        {failure === null ? (
          <ImageIcon aria-hidden className="text-kumo-subtle" size={40} />
        ) : (
          <Text variant="error">{t("previewError")}</Text>
        )}
      </span>
    );
  }
  return (
    /* biome-ignore lint/performance/noImgElement: previews a local file blob */
    <img alt="" className="h-24 w-full rounded-md object-contain" src={src} />
  );
}
