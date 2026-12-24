import { inside, opensAsFolder } from '../../shared/store.ts';
import { bytesOf } from '../../shared/store.ts';
import type { Item, Live } from '../../data/types.ts';

export type SortBy = 'name' | 'at' | 'bytes';
export interface Sort {
  by: SortBy;
  down: boolean;
}

export interface Row {
  item: Item;
  level: number;
  place: number;
  of: number;
}

function sorted(list: Item[], { by, down }: Sort): Item[] {
  const flip = down ? -1 : 1;
  const value = by === 'bytes' ? new Map(list.map((one) => [one.id, bytesOf(one)])) : null;
  return list.toSorted((a, b) => {
    if (by === 'name') {
      const kinds = Number(opensAsFolder(b)) - Number(opensAsFolder(a));
      return Number(a.closed ?? false) - Number(b.closed ?? false) || kinds || flip * a.name.localeCompare(b.name, 'en', { numeric: true });
    }
    return flip * (value ? (value.get(a.id) ?? 0) - (value.get(b.id) ?? 0) : a.at - b.at);
  });
}

/** Every row to show, with the insides of open folders in place. */
export function rowsOf(id: string, open: ReadonlySet<string>, sort: Sort, level = 0): Row[] {
  const list = sorted(inside(id), sort);
  return list.flatMap((item, i): Row[] => {
    const row = { item, level, place: i + 1, of: list.length };
    return open.has(item.id) && !item.closed ? [row, ...rowsOf(item.id, open, sort, level + 1)] : [row];
  });
}

const URGENT: Record<Live['tone'], number> = { quiet: 0, moving: 1, attention: 2, trouble: 3 };

/** What a closed folder should say: the most urgent thing happening anywhere
 * inside it. Quiet things stay inside. */
export function news(item: Item): { live: Live; from?: Item } | undefined {
  if (item.closed || item.id === 'archive') return undefined;
  if (item.live) return { live: item.live };
  let best: { live: Live; from: Item } | undefined;
  for (const child of inside(item.id)) {
    const one = news(child);
    if (!one || one.live.tone === 'quiet') continue;
    if (!best || URGENT[one.live.tone] > URGENT[best.live.tone]) best = { live: one.live, from: one.from ?? child };
  }
  return best;
}
