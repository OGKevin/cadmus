"use client";

import { useMemo, useSyncExternalStore } from "react";
import { logColumnsStore } from "@/lib/log-columns-store";
import type { FieldActions } from "./field-menu";

const SERVER_COLUMNS: string[] = [];

export function useLogColumns(): FieldActions {
  const columns = useSyncExternalStore(
    logColumnsStore.subscribe,
    logColumnsStore.current,
    () => SERVER_COLUMNS,
  );
  return useMemo(
    () => ({ columns, toggleColumn: logColumnsStore.toggle }),
    [columns],
  );
}
