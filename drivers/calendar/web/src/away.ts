// Lists with dates that somebody does not want to see among their events. A
// calendar keeps that by itself, for each person. A table has no place for it,
// so this device keeps it.

import { useSyncExternalStore } from 'react';

const NAME = 'calendar:away';
const tell = new Set<() => void>();
let kept: ReadonlySet<string> | undefined;

const read = (): ReadonlySet<string> => {
  if (kept) return kept;
  try {
    const all: unknown = JSON.parse(localStorage.getItem(NAME) ?? '[]');
    kept = new Set(Array.isArray(all) ? all.map(String) : []);
  } catch {
    kept = new Set();
  }
  return kept;
};

export function setAway(ref: string, away: boolean): void {
  const next = new Set(read());
  if (away) next.add(ref);
  else next.delete(ref);
  kept = next;
  try {
    localStorage.setItem(NAME, JSON.stringify([...next]));
  } catch {
    // It holds until the page is closed.
  }
  for (const one of tell) one();
}

export const useAway = (): ReadonlySet<string> => useSyncExternalStore((one) => {
  tell.add(one);
  return () => tell.delete(one);
}, read);
