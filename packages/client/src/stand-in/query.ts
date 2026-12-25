// Finds records the way `nbk-driver` says every store has to.

import type { NodeRecord, Only, Place, Query, Tally, Test } from '../generated.ts';

const rank = (value: unknown): number => (value === null || value === undefined ? 0 : typeof value === 'number' || typeof value === 'boolean' ? 1 : 2);
const text = (value: unknown): string => (typeof value === 'string' ? value : JSON.stringify(value)).replace(/[A-Z]/g, (c) => c.toLowerCase());
export function compare(a: unknown, b: unknown): number {
  const [x, y] = [rank(a), rank(b)];
  if (x !== y) return x - y;
  if (x === 1) return Number(a) - Number(b);
  if (x === 0) return 0;
  const [s, t] = [text(a), text(b)];
  return s < t ? -1 : s > t ? 1 : 0;
}
const exact = (a: unknown, b: unknown): boolean => a === b || (typeof a === 'object' && JSON.stringify(a) === JSON.stringify(b));

function passes({ field, is, value }: Only, record: NodeRecord): boolean {
  const found = record.fields[field] ?? null;
  switch (is) {
    case 'missing': return found === null;
    case 'there': return found !== null;
    case 'equal': return found !== null && exact(found, value);
    case 'not': return found === null || !exact(found, value);
    case 'one_of': return found !== null && Array.isArray(value) && value.some((one) => exact(found, one));
    case 'below': return found !== null && rank(found) === rank(value) && compare(found, value) < 0;
    case 'at_least': return found !== null && rank(found) === rank(value) && compare(found, value) >= 0;
    case 'has':
      if (typeof found === 'string') return typeof value === 'string' && text(found).includes(text(value));
      return Array.isArray(found) && found.some((one) => exact(one, value));
    default: {
      const never: never = is;
      return never;
    }
  }
}

/** Whether a test holds, also one that is put together from others. */
function holds(test: Test, record: NodeRecord): boolean {
  if ('all' in test) return test.all.every((one) => holds(one, record));
  if ('any' in test) return test.any.some((one) => holds(one, record));
  if ('none' in test) return !test.none.some((one) => holds(one, record));
  return passes(test, record);
}

export const placeOf = (query: Query, record: NodeRecord): Place => ({ values: (query.sort ?? []).map((one) => record.fields[one.field] ?? null), id: record.id });

function order(query: Query, a: Place, b: Place): number {
  for (const [i, sort] of (query.sort ?? []).entries()) {
    const [x, y] = [a.values[i] ?? null, b.values[i] ?? null];
    if (sort.empty_last && (x === null) !== (y === null)) return x === null ? 1 : -1;
    const found = compare(x, y);
    if (found !== 0) return sort.down ? -found : found;
  }
  return a.id < b.id ? -1 : a.id > b.id ? 1 : 0;
}

export const matching = (query: Query, records: Iterable<NodeRecord>): NodeRecord[] => [...records].filter((one) => one.kind === (query.kind ?? '') && (query.only ?? []).every((test) => holds(test, one)));

export function find(query: Query, records: Iterable<NodeRecord>): { items: NodeRecord[]; more: boolean } {
  const all = matching(query, records).map((record) => ({ record, place: placeOf(query, record) })).sort((a, b) => order(query, a.place, b.place));
  const { after } = query;
  const rest = after ? all.filter((one) => order(query, one.place, after) > 0) : all;
  const limit = query.limit || 100;
  return { items: rest.slice(0, limit).map((one) => one.record), more: rest.length > limit };
}

export function tally(query: Query, records: Iterable<NodeRecord>, by: string | null | undefined, sums: readonly string[]): Tally[] {
  const groups = new Map<string, Tally>();
  for (const record of matching(query, records)) {
    const value = by ? (record.fields[by] ?? null) : null;
    const key = JSON.stringify(value);
    const group = groups.get(key) ?? { value, count: 0, sums: sums.map(() => 0) };
    group.count += 1;
    group.sums = group.sums.map((sum, i) => sum + (Number(record.fields[sums[i] ?? '']) || 0));
    groups.set(key, group);
  }
  return [...groups.values()].sort((a, b) => compare(a.value, b.value));
}
