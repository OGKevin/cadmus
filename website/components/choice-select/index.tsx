import { Select } from "@cloudflare/kumo/components/select";
import type { SettingChoice } from "@/lib/companion";

function choiceLabel(choice: SettingChoice, value: unknown) {
  if (typeof value !== "string" || value === "") return null;
  return choice.options.find((option) => option.id === value)?.label ?? value;
}

export function ChoiceSelect({
  label,
  choice,
  disabled,
  placeholder,
  onUpdate,
}: {
  label: string;
  choice: SettingChoice;
  disabled: boolean;
  placeholder: string;
  onUpdate: (value: string) => void;
}) {
  return (
    <Select
      aria-label={label}
      className="w-full sm:w-64"
      disabled={disabled}
      placeholder={placeholder}
      renderValue={(value) => choiceLabel(choice, value)}
      value={choice.selected}
      onValueChange={(value) => {
        if (typeof value === "string") onUpdate(value);
      }}
    >
      {choice.options.map((option) => (
        <Select.Option key={option.id} value={option.id}>
          {option.label}
        </Select.Option>
      ))}
    </Select>
  );
}
