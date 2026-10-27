"use client";

import { Label } from "@cloudflare/kumo/components/label";
import { Text } from "@cloudflare/kumo/components/text";
import { Panel } from "@/components/panel";
import type { DirectoryListing, Setting, SettingInput } from "@/lib/companion";
import { ChecksSetting } from "./checks";
import { SettingControl } from "./control";
import { FinishedHelp } from "./finished-help";
import { LibrarySetting } from "./library";
import { PathSetting } from "./path";
import { RefreshRateSetting } from "./refresh-rate";

export function SettingRow({
  setting,
  pending = false,
  savedTick,
  onGetFile,
  onListDirectory,
  onUpdate,
}: {
  setting: Setting;
  pending?: boolean;
  savedTick?: number;
  onGetFile?: (path: string) => Promise<Blob>;
  onListDirectory?: (
    path: string,
    extensions?: string[],
  ) => Promise<DirectoryListing>;
  onUpdate: (value: SettingInput) => void;
}) {
  if (setting.kind === "refreshRate") {
    return (
      <RefreshRateSetting
        pending={pending}
        savedTick={savedTick}
        setting={setting}
        onUpdate={onUpdate}
      />
    );
  }

  if (setting.kind === "checks") {
    return (
      <ChecksSetting pending={pending} setting={setting} onUpdate={onUpdate} />
    );
  }

  if (setting.kind === "library") {
    return (
      <LibrarySetting
        pending={pending}
        savedTick={savedTick}
        setting={setting}
        onListDirectory={onListDirectory}
        onUpdate={onUpdate}
      />
    );
  }

  if (setting.kind === "path") {
    return (
      <PathSetting
        pending={pending}
        setting={setting}
        onListDirectory={onListDirectory}
        onUpdate={onUpdate}
      />
    );
  }

  return (
    <Panel className="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
      <div className="flex min-w-0 flex-col gap-1">
        {setting.protoId.kind === "SETTING_IDENTITY_KIND_FINISHED_ACTION" ? (
          <Label tooltip={<FinishedHelp inherit={false} />}>
            {setting.label}
          </Label>
        ) : (
          <Text aria-hidden as="span">
            {setting.label}
          </Text>
        )}
      </div>
      <SettingControl
        pending={pending}
        savedTick={savedTick}
        setting={setting}
        onGetFile={onGetFile}
        onListDirectory={onListDirectory}
        onUpdate={onUpdate}
      />
    </Panel>
  );
}
