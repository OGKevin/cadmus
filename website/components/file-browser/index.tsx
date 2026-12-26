"use client";

import { useEffect, useState } from "react";
import {
  CaretRightIcon,
  FolderSimpleIcon,
  ImageIcon,
} from "@phosphor-icons/react";
import { Button } from "@cloudflare/kumo/components/button";
import { LayerDialog } from "@cloudflare/kumo/components/layer-dialog";
import { Empty } from "@cloudflare/kumo/components/empty";
import { Loader } from "@cloudflare/kumo/components/loader";
import { Text } from "@cloudflare/kumo/components/text";
import { useTranslations } from "next-intl";
import {
  classifyCompanionFailure,
  type DirectoryListing,
} from "@/lib/companion";
import { CrumbNav, pathCrumbs, visibleCrumbs } from "./crumbs";
import { FileBrowserGrid } from "./grid";

export function DirectoryBrowser({
  listDirectory,
  initialPath = "",
  mode = "directory",
  extensions,
  onGetFile,
  onSelect,
  onClose,
}: {
  listDirectory: (
    path: string,
    extensions?: string[],
  ) => Promise<DirectoryListing>;
  initialPath?: string;
  mode?: "directory" | "file";
  extensions?: string[];
  onGetFile?: (path: string) => Promise<Blob>;
  onSelect: (path: string) => void;
  onClose: () => void;
}) {
  const t = useTranslations("companion");
  const [path, setPath] = useState(initialPath);
  const [root, setRoot] = useState("");
  const [result, setResult] = useState<{
    request: string;
    listing: DirectoryListing;
  } | null>(null);
  const [failure, setFailure] = useState<{
    request: string;
    message: string;
  } | null>(null);
  const fileMode = mode === "file";
  const listedExtensions =
    fileMode && extensions && extensions.length > 0 ? extensions : undefined;

  useEffect(() => {
    let cancelled = false;
    listDirectory(path, listedExtensions)
      .then((listing) => {
        if (cancelled) return;
        setResult({ request: path, listing });
        setFailure(null);
      })
      .catch((cause: unknown) => {
        if (cancelled) return;
        const outcome = classifyCompanionFailure(cause);
        if (outcome.kind === "visible") {
          setFailure({ request: path, message: outcome.message });
        }
      });
    return () => {
      cancelled = true;
    };
  }, [listDirectory, listedExtensions, path]);

  useEffect(() => {
    let cancelled = false;
    listDirectory("")
      .then((listing) => {
        if (!cancelled) setRoot(listing.path);
      })
      .catch(() => {
        if (!cancelled) setRoot("");
      });
    return () => {
      cancelled = true;
    };
  }, [listDirectory]);

  const listing = result?.request === path ? result.listing : null;
  const current = path || listing?.path || "";
  const errorMessage = failure?.request === path ? failure.message : null;
  const error = errorMessage !== null;
  const loading = !error && result?.request !== path;
  const entries = listing?.entries ?? [];
  const shown = fileMode ? entries : entries.filter((entry) => entry.directory);

  return (
    <LayerDialog.Root
      open
      onOpenChange={(next) => {
        if (!next) onClose();
      }}
    >
      <LayerDialog.Content size="lg" closeLabel={t("cancel")}>
        <LayerDialog.Title>
          {fileMode ? t("selectImage") : t("browseFolder")}
        </LayerDialog.Title>
        <LayerDialog.Body>
          <div className="flex flex-col gap-4 contain-inline-size">
            <CrumbNav
              crumbs={visibleCrumbs(pathCrumbs(current, root || undefined))}
              onOpen={setPath}
            />
            {error ? <Text variant="error">{t("browseError")}</Text> : null}
            {errorMessage ? (
              <Text variant="secondary">{errorMessage}</Text>
            ) : null}
            <div
              aria-busy={loading}
              className={
                fileMode
                  ? "max-h-[28rem] min-h-48 overflow-y-auto rounded-lg bg-kumo-tint [scrollbar-width:none] [&::-webkit-scrollbar]:hidden"
                  : "max-h-72 min-h-40 overflow-y-auto rounded-lg bg-kumo-tint [scrollbar-width:none] [&::-webkit-scrollbar]:hidden"
              }
            >
              {loading ? (
                <div className="flex justify-center py-8">
                  <Loader />
                </div>
              ) : null}
              {!loading && !error && shown.length === 0 ? (
                <Empty
                  icon={fileMode ? <ImageIcon /> : <FolderSimpleIcon />}
                  size="sm"
                  title={fileMode ? t("emptyImages") : t("emptyFolder")}
                />
              ) : null}
              {!loading && shown.length > 0 ? (
                fileMode ? (
                  <FileBrowserGrid
                    entries={shown}
                    onGetFile={onGetFile}
                    onOpenDir={setPath}
                    onSelect={onSelect}
                  />
                ) : (
                  <ul className="flex flex-col p-1">
                    {shown.map((entry) => (
                      <li key={entry.path}>
                        <Button
                          className="w-full justify-start"
                          icon={FolderSimpleIcon}
                          type="button"
                          variant="ghost"
                          onClick={() => setPath(entry.path)}
                        >
                          <span className="flex min-w-0 flex-1 items-center justify-between gap-2">
                            <span className="truncate">{entry.name}</span>
                            <CaretRightIcon
                              aria-hidden
                              className="text-kumo-subtle"
                              size={16}
                            />
                          </span>
                        </Button>
                      </li>
                    ))}
                  </ul>
                )
              ) : null}
            </div>
          </div>
        </LayerDialog.Body>
        {fileMode ? null : (
          <LayerDialog.Actions dismissLabel={t("cancel")}>
            <LayerDialog.Action
              disabled={!current || loading || error}
              type="button"
              onClick={() => onSelect(current)}
            >
              {t("selectFolder")}
            </LayerDialog.Action>
          </LayerDialog.Actions>
        )}
      </LayerDialog.Content>
    </LayerDialog.Root>
  );
}

export function PathBrowser({
  disabled,
  path,
  onListDirectory,
  browseLabel,
  onSelect,
}: {
  disabled: boolean;
  path: string;
  onListDirectory?: (
    path: string,
    extensions?: string[],
  ) => Promise<DirectoryListing>;
  browseLabel?: string;
  onSelect: (path: string) => void;
}) {
  const t = useTranslations("companion");
  const [open, setOpen] = useState(false);

  return (
    <div className="flex min-w-0 flex-col gap-2 sm:flex-row sm:items-center">
      <Text variant="secondary" size="sm">
        {path || t("browse")}
      </Text>
      <Button
        disabled={disabled || !onListDirectory}
        size="sm"
        type="button"
        variant="secondary"
        aria-label={browseLabel}
        onClick={() => setOpen(true)}
      >
        {t("browse")}
      </Button>
      {open && onListDirectory ? (
        <DirectoryBrowser
          initialPath={path}
          listDirectory={onListDirectory}
          onClose={() => setOpen(false)}
          onSelect={(next) => {
            setOpen(false);
            onSelect(next);
          }}
        />
      ) : null}
    </div>
  );
}
