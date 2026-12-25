// A second time zone beside the hours, for a trip. It is only about this device,
// so the device keeps it.

import { useSyncExternalStore } from 'react';
import { isZone } from './days.ts';

const NAME = 'calendar:beside';
const tell = new Set<() => void>();
let kept: string | null | undefined;

const read = (): string | null => {
  if (kept !== undefined) return kept;
  try {
    kept = localStorage.getItem(NAME);
  } catch {
    kept = null;
  }
  if (kept !== null && !isZone(kept)) kept = null;
  return kept;
};

export function setBeside(zone: string | null): void {
  kept = zone;
  try {
    if (zone === null) localStorage.removeItem(NAME);
    else localStorage.setItem(NAME, zone);
  } catch {
    // It holds until the page is closed.
  }
  for (const one of tell) one();
}

export const useBeside = (): string | null => useSyncExternalStore((one) => {
  tell.add(one);
  return () => tell.delete(one);
}, read);

/** Every zone the browser knows, to choose from. */
export const zones = (): string[] => {
  const all = (Intl as { supportedValuesOf?: (key: string) => string[] }).supportedValuesOf?.('timeZone') ?? [];
  return all.length > 0 ? all : ['UTC', 'Europe/London', 'Europe/Berlin', 'America/New_York', 'America/Los_Angeles', 'Asia/Tokyo', 'Australia/Sydney'];
};
