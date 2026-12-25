// How a long list is cut into slices of time.

import type { NodeRecord } from '@node-black/client';

export interface Slice {
  from: number | undefined;
  below: number | undefined;
}

/** The slices between the borders, newest first. The last one is open. */
export function slicesOf(borders: readonly number[]): Slice[] {
  return [...borders, undefined].map((from, i) => ({ from, below: i === 0 ? undefined : borders[i - 1] }));
}

/** Where the next border goes: the oldest thing that is certainly complete. An
 * inbox that has more could still have something between its last one and the
 * last one of another. */
export function borderOf(open: readonly { items: readonly NodeRecord[]; more: boolean }[], by: string): number | undefined {
  const ends = open.filter((one) => one.more).map((one) => Number(one.items.at(-1)?.fields[by] ?? 0));
  return ends.length > 0 ? Math.max(...ends) : undefined;
}
