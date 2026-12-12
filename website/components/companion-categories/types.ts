import type {
  DirectoryListing,
  SettingsDocument,
  SettingsPatch,
} from "@/lib/companion";

export type SectionProps = {
  settings: SettingsDocument;
  busy: (key: string) => boolean;
  onPatch: (key: string, patch: SettingsPatch) => void;
  onRequest: (
    key: string,
    run: (token: string) => Promise<SettingsDocument>,
  ) => void;
  onListDirectory?: (
    path: string,
    extensions?: string[],
  ) => Promise<DirectoryListing>;
  onGetFile?: (path: string) => Promise<Blob>;
};
