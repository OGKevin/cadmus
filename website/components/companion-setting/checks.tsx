"use client";

import { Switch } from "@cloudflare/kumo/components/switch";
import { Text } from "@cloudflare/kumo/components/text";
import { Panel } from "@/components/panel";
import { EXTENSIONS, type Extension } from "@/lib/companion";

export function extensionLabel(extension: Extension) {
  return extension.replace(/^EXTENSION_/, "").toUpperCase();
}

export function ExtensionChecks({
  label,
  selected,
  disabled,
  onUpdate,
}: {
  label: string;
  selected: Extension[];
  disabled: boolean;
  onUpdate: (next: Extension[]) => void;
}) {
  return (
    <Panel className="flex flex-col gap-3">
      <Text aria-hidden as="span">
        {label}
      </Text>
      <div className="grid grid-cols-2 gap-x-6 gap-y-2 sm:grid-cols-4">
        {EXTENSIONS.map((extension) => {
          const on = selected.includes(extension);
          return (
            <div key={extension} className="flex items-center gap-3">
              <Switch
                aria-label={extensionLabel(extension)}
                checked={on}
                disabled={disabled}
                onCheckedChange={(checked) =>
                  onUpdate(
                    checked
                      ? EXTENSIONS.filter(
                          (item) =>
                            item === extension || selected.includes(item),
                        )
                      : selected.filter((item) => item !== extension),
                  )
                }
              />
              <Text>{extensionLabel(extension)}</Text>
            </div>
          );
        })}
      </div>
    </Panel>
  );
}
