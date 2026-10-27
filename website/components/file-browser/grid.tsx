import { Button } from "@cloudflare/kumo/components/button";
import { FolderSimpleIcon } from "@phosphor-icons/react";
import type { DirectoryEntry } from "@/lib/companion";
import { FileThumb } from "./preview";

export function FileBrowserGrid({
  entries,
  onGetFile,
  onOpenDir,
  onSelect,
}: {
  entries: DirectoryEntry[];
  onGetFile?: (path: string) => Promise<Blob>;
  onOpenDir: (path: string) => void;
  onSelect: (path: string) => void;
}) {
  const directories = entries.filter((entry) => entry.directory);
  const files = entries.filter((entry) => !entry.directory);

  return (
    <ul className="grid grid-cols-2 gap-2 p-2 sm:grid-cols-3">
      {directories.map((entry) => (
        <li key={entry.path}>
          <Button
            className="h-full w-full flex-col items-center justify-center gap-2 py-4"
            icon={FolderSimpleIcon}
            type="button"
            variant="ghost"
            onClick={() => onOpenDir(entry.path)}
          >
            <span className="w-full truncate text-center">{entry.name}</span>
          </Button>
        </li>
      ))}
      {files.map((entry) => (
        <li key={entry.path}>
          <Button
            className="h-full w-full flex-col items-stretch gap-2 py-2"
            type="button"
            variant="ghost"
            onClick={() => onSelect(entry.path)}
          >
            <FileThumb path={entry.path} onGetFile={onGetFile} />
            <span className="w-full truncate text-center text-sm">
              {entry.name}
            </span>
          </Button>
        </li>
      ))}
    </ul>
  );
}
