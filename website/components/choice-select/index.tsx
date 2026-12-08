import { Select } from "@cloudflare/kumo/components/select";

export type ChoiceOption<T extends string = string> = { id: T; label: string };

function choiceLabel<T extends string>(
  options: ChoiceOption<T>[],
  value: unknown,
) {
  if (typeof value !== "string" || value === "") return null;
  return options.find((option) => option.id === value)?.label ?? value;
}

export function ChoiceSelect<T extends string>({
  label,
  value,
  options,
  disabled,
  placeholder,
  onUpdate,
}: {
  label: string;
  value: T | "";
  options: ChoiceOption<T>[];
  disabled: boolean;
  placeholder: string;
  onUpdate: (value: T) => void;
}) {
  return (
    <Select
      aria-label={label}
      className="w-full sm:w-64"
      disabled={disabled}
      placeholder={placeholder}
      renderValue={(selected) => choiceLabel(options, selected)}
      value={value === "" ? null : value}
      onValueChange={(next) => {
        const option = options.find((item) => item.id === next);
        if (option) onUpdate(option.id);
      }}
    >
      {options.map((option) => (
        <Select.Option key={option.id} value={option.id}>
          {option.label}
        </Select.Option>
      ))}
    </Select>
  );
}
