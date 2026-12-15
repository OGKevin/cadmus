import type { ReactNode } from "react";
import { Panel } from "@/components/panel";

export function Card({ children }: { children: ReactNode }) {
  return (
    <Panel className="flex w-full min-w-0 flex-col gap-3 bg-transparent">
      {children}
    </Panel>
  );
}
