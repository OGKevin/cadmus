import type { ComponentProps } from "react";
import { CheckIcon } from "@phosphor-icons/react";
import { Input } from "@cloudflare/kumo/components/input";

export function SavedInput({
  className,
  savedLabel,
  tick,
  ...props
}: ComponentProps<typeof Input> & { savedLabel: string; tick: number }) {
  return (
    <div className={`relative ${className ?? ""}`}>
      <Input {...props} className="w-full pr-9" />
      <span
        aria-live="polite"
        className="pointer-events-none absolute inset-y-0 right-2 inline-flex w-5 items-center justify-center"
      >
        <SavedMark label={savedLabel} tick={tick} />
      </span>
    </div>
  );
}

export function SavedMark({ tick, label }: { tick: number; label: string }) {
  if (tick <= 0) return null;
  return (
    <>
      <CheckIcon
        key={tick}
        aria-hidden
        className="companion-saved text-kumo-link"
        size={18}
        weight="bold"
      />
      <span className="sr-only">{label}</span>
    </>
  );
}
