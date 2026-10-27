import type { ComponentProps } from "react";
import { cn } from "@cloudflare/kumo";

export function Panel({ className, ...props }: ComponentProps<"div">) {
  return (
    <div
      {...props}
      className={cn(
        "rounded-xl border border-kumo-line bg-kumo-base p-4",
        className,
      )}
    />
  );
}
