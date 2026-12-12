import type { ReactNode } from "react";
import { Label } from "@cloudflare/kumo/components/label";

export function LabeledField({
  caption,
  help,
  children,
}: {
  caption: string;
  help?: ReactNode;
  children: ReactNode;
}) {
  return (
    <div className="flex min-w-0 flex-col gap-1">
      <Label tooltip={help}>{caption}</Label>
      {children}
    </div>
  );
}
