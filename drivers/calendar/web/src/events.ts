// What the calendar draws: events of the calendar driver, and anything else with
// a date, such as rows of a table.

import type { Entry, NodeRecord } from '@node-black/client';
import type { Shade, Tint } from '@node-black/ui';
import { DAY, type DayNumber, fromDate, type ZoneClock } from './days.ts';

export type Which = 'one' | 'later' | 'all';
export type Reply = 'yes' | 'maybe' | 'no';

/** One time of an event, the way `look` gives it. */
export interface Seen {
  id: string;
  key?: string;
  title: string;
  /** A moment, or a day for something that takes whole days. */
  start: number | string;
  /** The end, or the last day. */
  end: number | string;
  /** What the clock says where it belongs. */
  from?: string;
  to?: string;
  zone?: string;
  to_zone?: string;
  place?: string;
  url?: string;
  color?: Tint;
  busy: boolean;
  status?: 'sure' | 'maybe' | 'cancelled';
  private?: boolean;
  by?: string;
  invited?: boolean;
  repeats?: boolean;
  changed?: boolean;
  answer?: Reply;
}

/** One thing in the calendar, placed for whoever is looking. */
export interface Placed {
  /** Different for everything on screen. */
  uid: string;
  title: string;
  /** On the clock of whoever looks, in milliseconds. */
  from: number;
  to: number;
  /** Whether it takes whole days. */
  days: boolean;
  tint: Tint | Shade;
  /** A task or a row is drawn lightly, and cannot be stretched. */
  light: boolean;
  done?: boolean;
  /** Where it lives, for something that is not an event of ours. */
  home?: string;
  calendar: Entry;
  seen: Seen;
  /** Whether whoever looks may move it. */
  moves: boolean;
}

/** Many calendars are called `calendar`: one's own, the company's, a friend's.
 * Those with the same name say where they are as well, and as much of the way
 * as it takes to tell them apart: `yours / calendar` and `company / calendar`. */
export function named<T extends Pick<Entry, 'ref' | 'name' | 'above'>>(all: readonly T[], me: string): T[] {
  const same = (one: T, other: T) => one.name.trim().toLowerCase() === other.name.trim().toLowerCase();
  const way = (one: T, steps: number): string => {
    if (one.above.length === 0) return 'shared with you';
    return one.above.at(-1)?.ref === `node:${me}` ? 'yours' : one.above.slice(-steps).map((folder) => folder.name).join(' / ');
  };
  return all.map((one) => {
    const others = all.filter((other) => other.ref !== one.ref && same(one, other));
    if (others.length === 0) return one;
    let steps = 1;
    while (steps < one.above.length && others.some((other) => way(other, steps) === way(one, steps))) steps += 1;
    return { ...one, name: `${way(one, steps)} / ${one.name}` };
  });
}

/** A color for each calendar that nobody chose one for. It stays when a calendar
 * is renamed and when a new one comes, and two only share one if there are more
 * calendars than colors. */
export function colored<C>(all: readonly Pick<Entry, 'ref' | 'made'>[], colors: readonly C[]): Map<string, C> {
  const out = new Map<string, C>();
  const oldest = [...all].sort((a, b) => (a.made ?? 0) - (b.made ?? 0) || (a.ref < b.ref ? -1 : 1));
  for (const { ref } of oldest) {
    let number = 0;
    for (const letter of ref) number = (number * 31 + letter.charCodeAt(0)) % 1_000_003;
    const own = colors.map((_, i) => colors[(number + i) % colors.length] as C);
    const free = own.find((color) => ![...out.values()].includes(color)) ?? own[0];
    if (free !== undefined) out.set(ref, free);
  }
  return out;
}

/** Puts an event on the clock of whoever looks. */
export function place(seen: Seen, calendar: Entry, tint: Tint | Shade, zone: ZoneClock, moves: boolean): Placed {
  const days = typeof seen.start === 'string';
  const from = typeof seen.start === 'string' ? fromDate(seen.start) * DAY : zone.toClock(seen.start);
  const to = typeof seen.end === 'string' ? (fromDate(seen.end) + 1) * DAY : zone.toClock(seen.end);
  return {
    uid: `${calendar.ref}#${seen.id}${seen.key ? `@${seen.key}` : ''}`,
    // A night in which clocks go back can end before it began.
    title: seen.title, from, to: Math.max(to, from), days, tint: seen.color ?? tint, light: false, calendar, seen, moves,
  };
}

/** A row or a task, drawn lightly. It is changed where it lives. */
export function row(record: NodeRecord, home: string, fields: Record<string, string>, node: Entry, tint: Tint | Shade, zone: ZoneClock): Placed | null {
  const get = (name: string) => record.fields[fields[name] ?? ''];
  const start = get('start') ?? get('due');
  if (typeof start !== 'number' && typeof start !== 'string') return null;
  const end = get('end') ?? start;
  const days = typeof start === 'string';
  const from = typeof start === 'string' ? fromDate(start) * DAY : zone.toClock(start);
  const to = typeof end === 'string' ? (fromDate(end) + 1) * DAY : typeof end === 'number' ? zone.toClock(end) : from;
  if (Number.isNaN(from) || Number.isNaN(to)) return null;
  const title = String(get('title') ?? 'Untitled');
  const done = get('done') === true;
  return {
    uid: `${node.ref}#${record.id}`, home, title, from, to: Math.max(from, to), days, tint, light: true, done, calendar: node, moves: false,
    seen: { id: record.id, title, start, end: typeof end === 'number' || typeof end === 'string' ? end : start, busy: false },
  };
}

/** Whether it belongs above the hours: whole days, or a day and more. */
export const isLong = (one: Placed): boolean => one.days || one.to - one.from >= DAY;

/** The first and the last day it is on. Something that ends at midnight is not
 * on the next day. */
export const daysOf = (one: Placed): [DayNumber, DayNumber] => {
  const first = Math.floor(one.from / DAY);
  return [first, Math.max(first, Math.ceil(one.to / DAY) - 1)];
};
