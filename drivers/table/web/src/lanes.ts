// The lanes of a board: one for each group, with the rows in it, and what it
// means for a row to be put into another one.

import type { Tint } from '@node-black/ui';
import { type Cell, choiceOf } from './change.ts';
import { type Field, type Looked, typed, type Value } from './model.ts';

export interface RowLane {
  /** The number of the group, as text. */
  id: string;
  name: string;
  tint: Tint | undefined;
  value: Value;
  /** The first ones, as many as are drawn. */
  ids: readonly string[];
  /** How many there are. */
  count: number;
}

/** @param most How many cards a lane has at most. */
export function lanesOf(looked: Looked, grouped: Field | undefined, name: (value: Value, name: string) => string, most: number): RowLane[] {
  let from = 0;
  return (looked.groups ?? []).map((group, i): RowLane => {
    const many = group.rows ?? group.count;
    const ids = (looked.order ?? []).slice(from, from + Math.min(many, most));
    from += many;
    const none = group.value === null || group.value === undefined;
    return { id: String(i), name: none ? `No ${grouped?.name.toLowerCase() ?? 'group'}` : name(group.value, group.name), tint: grouped && choiceOf(grouped, group.value)?.tint, value: group.value ?? null, ids, count: many };
  });
}

/** Why a row cannot be put into the lanes of this field by hand. */
export function whyNot(grouped: Field | undefined): string | undefined {
  if (!grouped) return 'Needs a field to group by';
  return typed(grouped) ? undefined : `${grouped.name} is worked out`;
}

/** What a row gets in its new lane. One that is in several lanes, for two tags
 * or two people, leaves only the one it was taken from. */
export function valueIn(grouped: Field, now: Value, from: Value, to: Value): Value {
  if (!grouped.many && grouped.type !== 'several_of') return to;
  const kept = (Array.isArray(now) ? (now as Value[]) : now === null || now === undefined ? [] : [now]).filter((one) => one !== from && one !== to);
  const next = to === null ? kept : [...kept, to];
  return next.length > 0 ? next : null;
}

/** Where it goes in the order made by hand. Sorted by something else, a place
 * says nothing, so only the lane changes. */
export function placeIn(lane: RowLane, before: string | null, sorted: boolean, row: string): { before?: string; after?: string } {
  if (sorted) return {};
  if (before !== null) return { before };
  const last = lane.ids.filter((id) => id !== row).at(-1);
  return last === undefined ? {} : { after: last };
}

export const cellFor = (field: Field, value: Value): Cell => ({ row: '', field, value });
