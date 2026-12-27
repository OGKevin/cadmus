export const LOG_COLUMNS_KEY = "cadmus-log-columns";

const NO_COLUMNS: string[] = [];

function parseStoredColumns(raw: string | null): string[] {
  if (raw === null) return NO_COLUMNS;
  let parsed: unknown;
  try {
    parsed = JSON.parse(raw);
  } catch {
    return NO_COLUMNS;
  }
  if (!Array.isArray(parsed)) return NO_COLUMNS;
  const unique: string[] = [];
  for (const entry of parsed) {
    if (typeof entry !== "string") return NO_COLUMNS;
    if (!unique.includes(entry)) unique.push(entry);
  }
  return unique.length === 0 ? NO_COLUMNS : unique;
}

function readStoredColumns(): string[] {
  try {
    return parseStoredColumns(window.localStorage.getItem(LOG_COLUMNS_KEY));
  } catch {
    return NO_COLUMNS;
  }
}

function writeStoredColumns(next: string[]) {
  try {
    window.localStorage.setItem(LOG_COLUMNS_KEY, JSON.stringify(next));
  } catch {
    return;
  }
}

/**
 * The Log fields shown as columns, kept in `localStorage` for every log. When
 * storage fails, they last until the page closes.
 */
export function createLogColumnsStore() {
  const listeners = new Set<() => void>();
  let columns: string[] | null = null;

  function current(): string[] {
    columns ??= readStoredColumns();
    return columns;
  }

  return {
    current,
    subscribe(listener: () => void) {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
    toggle(key: string) {
      const shown = current();
      columns = shown.includes(key)
        ? shown.filter((entry) => entry !== key)
        : [...shown, key];
      writeStoredColumns(columns);
      for (const listener of listeners) listener();
    },
  };
}

export const logColumnsStore = createLogColumnsStore();
