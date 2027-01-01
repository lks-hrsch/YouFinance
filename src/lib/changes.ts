import type { Changes } from "./tools";

/** What the user changed: new values, and null for what was cleared. */
export function changes<T extends object>(
  before: Partial<T>,
  after: Partial<T>
): Changes<T> {
  const changed: Changes<T> = {};
  for (const key of new Set([...Object.keys(before), ...Object.keys(after)])) {
    const field = key as keyof T;
    if (JSON.stringify(before[field]) !== JSON.stringify(after[field])) {
      changed[field] = after[field] ?? null;
    }
  }
  return changed;
}
