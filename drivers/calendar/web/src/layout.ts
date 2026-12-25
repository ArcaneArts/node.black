// Where things go when several happen at once.

import { DAY, type DayNumber, HOUR } from './days.ts';
import { daysOf, type Placed } from './events.ts';

/** An event in a column of hours. */
export interface Block {
  one: Placed;
  /** In minutes of the day. */
  top: number;
  bottom: number;
  /** From 0 to 1 across the day. */
  left: number;
  width: number;
  /** Whether it goes on in the day before or after. */
  before: boolean;
  after: boolean;
}

/** The hour at the top when days are opened: the one before now if today is among
 * them, or else the morning. At night that is the morning too, or the whole day
 * would be below. */
export function opensAt(now: number, day: DayNumber, count: number): number {
  const [today, clock] = [Math.floor(now / DAY), (now % DAY) / HOUR];
  return today >= day && today < day + count && clock >= 6 ? clock - 1.5 : 7.5;
}

/** Short things are drawn as long as this, or nobody could read or hold them. */
export const SHORTEST = 24;

/** Lays out one day. Things that overlap stand side by side, and each is as wide
 * as the room beside it allows. The same events always give the same picture,
 * whatever order they arrive in. */
export function layDay(all: readonly Placed[], day: DayNumber): Block[] {
  const start = day * DAY;
  const minutes = (at: number) => (at - start) / 60_000;
  const blocks = all
    .filter((one) => one.from < start + DAY && (one.to > start || one.from === one.to && one.from >= start))
    .map((one): Block => {
      const top = Math.max(0, minutes(one.from));
      const bottom = Math.min(1440, minutes(one.to));
      return { one, top: Math.min(top, 1440 - SHORTEST), bottom: Math.min(1440, Math.max(bottom, top + SHORTEST)), left: 0, width: 1, before: one.from < start, after: one.to > start + DAY };
    })
    .sort((a, b) => a.top - b.top || b.bottom - a.bottom || (a.one.uid < b.one.uid ? -1 : 1));

  for (let first = 0; first < blocks.length;) {
    // Everything that hangs together, so one busy hour does not make the whole
    // day narrow.
    let last = first;
    let end = blocks[first]!.bottom;
    while (last + 1 < blocks.length && blocks[last + 1]!.top < end) {
      last += 1;
      end = Math.max(end, blocks[last]!.bottom);
    }
    const group = blocks.slice(first, last + 1);
    const columns: Block[][] = [];
    const column = new Map<Block, number>();
    for (const block of group) {
      const free = columns.findIndex((others) => others[others.length - 1]!.bottom <= block.top);
      const at = free === -1 ? columns.push([]) - 1 : free;
      columns[at]!.push(block);
      column.set(block, at);
    }
    for (const block of group) {
      const at = column.get(block)!;
      let wide = 1;
      while (at + wide < columns.length && columns[at + wide]!.every((other) => other.bottom <= block.top || other.top >= block.bottom)) wide += 1;
      block.left = at / columns.length;
      block.width = wide / columns.length;
    }
    first = last + 1;
  }
  return blocks;
}

/** An event as a bar over several days. */
export interface Bar {
  one: Placed;
  /** Which line, from the top. */
  row: number;
  /** Days from the first one shown. */
  from: number;
  long: number;
  before: boolean;
  after: boolean;
}

/** Lays out bars over some days in a row. What is longest is highest, and a bar
 * keeps its line over all of its days. */
export function layBars(all: readonly Placed[], first: DayNumber, days: number): Bar[] {
  const rows: boolean[][] = [];
  return all
    .map((one) => ({ one, on: daysOf(one) }))
    .filter(({ on: [from, to] }) => from < first + days && to >= first)
    .sort((a, b) => a.on[0] - b.on[0] || b.on[1] - a.on[1] || Number(b.one.days) - Number(a.one.days) || a.one.from - b.one.from || (a.one.uid < b.one.uid ? -1 : 1))
    .map(({ one, on: [start, end] }) => {
      const from = Math.max(0, start - first);
      const to = Math.min(days - 1, end - first);
      const free = (row: boolean[]) => !row.slice(from, to + 1).some(Boolean);
      let row = rows.findIndex(free);
      if (row === -1) row = rows.push([]) - 1;
      for (let day = from; day <= to; day += 1) rows[row]![day] = true;
      return { one, row, from, long: to - from + 1, before: start < first, after: end >= first + days };
    });
}

/** What fits in each day of a week in the month view, and how many are left. */
export function fitBars(bars: readonly Bar[], days: number, lines: number): { shown: Bar[]; more: number[] } {
  const count = Array.from({ length: days }, (_, day) => bars.filter((bar) => bar.from <= day && day < bar.from + bar.long).length);
  const deepest = Array.from({ length: days }, (_, day) => Math.max(0, ...bars.filter((bar) => bar.from <= day && day < bar.from + bar.long).map((bar) => bar.row + 1)));
  // The last line says how many more there are, but only where some are.
  const full = deepest.map((deep) => deep > lines);
  const fits = (bar: Bar) => {
    for (let day = bar.from; day < bar.from + bar.long; day += 1) if (bar.row >= (full[day] ? lines - 1 : lines)) return false;
    return true;
  };
  const shown = bars.filter(fits);
  const more = count.map((all, day) => all - shown.filter((bar) => bar.from <= day && day < bar.from + bar.long).length);
  return { shown, more };
}
