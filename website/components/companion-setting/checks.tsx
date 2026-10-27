import { Switch } from "@cloudflare/kumo/components/switch";
import { Text } from "@cloudflare/kumo/components/text";
import { Panel } from "@/components/panel";
import type { CheckItem, Setting, SettingInput } from "@/lib/companion";

function flipCheckItem(items: CheckItem[], id: string): CheckItem[] {
  return items.map((item) =>
    item.id === id ? { ...item, on: !item.on } : item,
  );
}

export function ChecksSetting({
  setting,
  pending,
  onUpdate,
}: {
  setting: Extract<Setting, { kind: "checks" }>;
  pending: boolean;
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
      {setting.items.map((item) => (
        <div key={item.id} className="flex items-center justify-between gap-3">
          <Text>{item.label}</Text>
          <Switch
            aria-label={item.label}
            checked={item.on}
            disabled={disabled}
            onCheckedChange={() =>
              onUpdate({ items: flipCheckItem(setting.items, item.id) })
            }
          />
        </div>
      ))}
    </Panel>
  );
}
