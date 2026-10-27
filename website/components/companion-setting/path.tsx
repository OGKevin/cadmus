import { PathBrowser } from "@/components/file-browser";
import { Panel } from "@/components/panel";
import { Text } from "@cloudflare/kumo/components/text";
import type { DirectoryListing, Setting, SettingInput } from "@/lib/companion";

export function PathSetting({
  setting,
  pending,
  onListDirectory,
  onUpdate,
}: {
  setting: Extract<Setting, { kind: "path" }>;
  pending: boolean;
  onListDirectory?: (
    path: string,
    extensions?: string[],
  ) => Promise<DirectoryListing>;
  onUpdate: (value: SettingInput) => void;
}) {
  const disabled = pending;

  return (
    <Panel className="flex flex-col gap-3">
      <div className="flex min-w-0 flex-col gap-1">
        <Text aria-hidden as="span">
          {setting.label}
        </Text>
      </div>
      <PathBrowser
        disabled={disabled}
        path={setting.path}
        onListDirectory={onListDirectory}
        onSelect={(path) => onUpdate({ path })}
      />
    </Panel>
  );
}
