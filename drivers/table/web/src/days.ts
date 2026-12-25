// Rows on days: which days a month shows, which rows are on them, and what a row
// gets when it is dragged to another one. Days are written `2026-12-24` and
// counted without a clock, so no change of the clocks can move one.

import type { Words } from '@node-black/ui';
import { type Field, type Row, type Value, typed } from './model.ts';

const DAY = 86_400_000;
const number = (day: string): number => Date.parse(`${day}T00:00:00Z`) / DAY;
const written = (at: number): string => new Date(at * DAY).toISOString().slice(0, 10);
export const plus = (day: string, by: number): string => written(number(day) + by);
export const between = (a: string, b: string): number => number(b) - number(a);

/** The six weeks around a month, from a Monday. */
export function monthOf(day: string): { first: string; days: string[] } {
  const first = `${day.slice(0, 8)}01`;
  const monday = plus(first, -((new Date(`${first}T00:00:00Z`).getUTCDay() + 6) % 7));
  return { first, days: Array.from({ length: 42 }, (_, i) => plus(monday, i)) };
}
/** The first day of another month. */
export function turned(first: string, by: number): string {
  const [y = 0, m = 1] = first.split('-').map(Number);
  return new Date(Date.UTC(y, m - 1 + by, 1)).toISOString().slice(0, 10);
}

export interface Span { row: Row; from: string; to: string; /** Its time of day, if it has one. */ at: number | undefined }

/** When a row is, by its date. The last day is included. */
export function spanOf(row: Row, field: Field, { date, fromDate }: Pick<Words, 'date' | 'fromDate'>): Span | undefined {
  const dayOf = (value: Value): string | undefined => (typeof value === 'number' ? date(value) : typeof value === 'string' && fromDate(value) !== null ? value : undefined);
  const [start, end] = [row.values[field.id], row.values[`${field.id}__end`]];
  const from = dayOf(start);
  if (from === undefined) return undefined;
  // Something that ends at midnight does not touch the day that begins then.
  const last = typeof end === 'number' && typeof start === 'number' && end > start ? dayOf(end - 1) : dayOf(end);
  return { row, from, to: last !== undefined && last > from ? last : from, at: typeof start === 'number' ? start : undefined };
}

/** What is on each day, what lasts longer first, and then by the clock. */
export function onDays(spans: readonly Span[], days: readonly string[]): Map<string, Span[]> {
  const out = new Map(days.map((day) => [day, [] as Span[]]));
  const [first, last] = [days[0] ?? '', days.at(-1) ?? ''];
  const sorted = spans.toSorted((a, b) => between(b.from, b.to) - between(a.from, a.to) || (a.at ?? 0) - (b.at ?? 0));
  for (const span of sorted) for (let day = span.from < first ? first : span.from; day <= span.to && day <= last; day = plus(day, 1)) out.get(day)?.push(span);
  return out;
}

/** The dates of a row after it moved by some days. A moment keeps its hour, also
 * over a change of the clocks. */
export function movedBy(row: Row, field: Field, by: number): Value {
  const move = (value: Value): Value => {
    if (typeof value === 'string') return plus(value, by);
    if (typeof value !== 'number') return value;
    const at = new Date(value);
    return new Date(at.getFullYear(), at.getMonth(), at.getDate() + by, at.getHours(), at.getMinutes(), at.getSeconds()).getTime();
  };
  const [start, end] = [row.values[field.id], row.values[`${field.id}__end`]];
  return end === undefined || end === null ? move(start) : { start: move(start), end: move(end) };
}

/** The dates after one end was pulled. Neither end passes the other. */
export function pulled(row: Row, field: Field, side: 'start' | 'end', by: number): Value {
  const [start, end] = [row.values[field.id], row.values[`${field.id}__end`] ?? row.values[field.id]];
  const only = (value: Value) => movedBy({ id: '', values: { [field.id]: value } }, field, by);
  const next = side === 'start' ? { start: only(start), end } : { start, end: only(end) };
  return (next.end as string | number) < (next.start as string | number) ? { start: side === 'start' ? end : start, end: side === 'start' ? end : start } : next;
}

/** The date a view goes by: the one it says, or the one that counts. */
export const dateOf = (fields: readonly Field[], wanted: unknown): Field | undefined =>
  fields.find((one) => one.id === wanted && one.type === 'date') ?? fields.find((one) => one.type === 'date' && one.main) ?? fields.find((one) => one.type === 'date');

/** Rows that touch these days, for the driver. */
export const touching = (field: Field, from: string, to: string): unknown => ({ all: [{ field: field.id, is: 'at_most', value: to }, { field: field.id, is: 'at_least', value: from }] });
export const movable = (field: Field, may: boolean): boolean => may && typed(field);
