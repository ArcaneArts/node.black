// Days as numbers, counted from 1970-01-01, and what a clock says in a zone.
// The same sums as `days.rs` in the driver.

export const MINUTE = 60_000;
export const HOUR = 60 * MINUTE;
export const DAY = 24 * HOUR;

/** A day as a number, so "a week later" is `+ 7`. */
export type DayNumber = number;

/** `2026-12-24` */
export const toDate = (day: DayNumber): string => new Date(day * DAY).toISOString().slice(0, 10);
export const fromDate = (date: string): DayNumber => Date.parse(`${date.slice(0, 10)}T00:00:00Z`) / DAY;

/** 0 for Monday to 6 for Sunday. */
export const weekday = (day: DayNumber): number => (((day + 3) % 7) + 7) % 7;
/** The first day of the week a day is in. `starts` is the weekday it starts on. */
export const weekOf = (day: DayNumber, starts = 0): DayNumber => day - ((weekday(day) - starts + 7) % 7);

export interface Parts {
  year: number;
  /** From 1. */
  month: number;
  day: number;
}
export const partsOf = (day: DayNumber): Parts => {
  const at = new Date(day * DAY);
  return { year: at.getUTCFullYear(), month: at.getUTCMonth() + 1, day: at.getUTCDate() };
};
export const monthOf = (day: DayNumber): DayNumber => {
  const { year, month } = partsOf(day);
  return Date.UTC(year, month - 1, 1) / DAY;
};
/** The first of a month some months later. */
export const addMonths = (day: DayNumber, months: number): DayNumber => {
  const { year, month } = partsOf(day);
  return Date.UTC(year, month - 1 + months, 1) / DAY;
};

/** Which week of the year, the way ISO counts. */
export const weekNumber = (day: DayNumber): number => {
  const thursday = weekOf(day) + 3;
  return Math.floor((thursday - Date.UTC(partsOf(thursday).year, 0, 1) / DAY) / 7) + 1;
};

/** What clocks say in one place. A time on a clock is written as milliseconds
 * since 1970 on that same clock, so days and minutes are plain sums. */
export interface ZoneClock {
  readonly name: string;
  toClock: (moment: number) => number;
  /** A time that is skipped counts as an hour later, and one that comes twice as
   * the first, the same as in the driver. */
  toMoment: (clock: number) => number;
}

const clocks = new Map<string, ZoneClock>();

export function zoneClock(name: string): ZoneClock {
  const known = clocks.get(name);
  if (known) return known;
  const numbers = new Intl.DateTimeFormat('en-GB', { timeZone: name, year: 'numeric', month: 'numeric', day: 'numeric', hour: 'numeric', minute: 'numeric', second: 'numeric', hourCycle: 'h23' });
  // Asking the browser takes a hundred times longer than a sum, and clocks only
  // change at whole quarters.
  const quarters = new Map<number, number>();
  const ahead = (moment: number): number => {
    const quarter = Math.floor(moment / (15 * MINUTE));
    const seen = quarters.get(quarter);
    if (seen !== undefined) return seen;
    const all: Partial<Record<Intl.DateTimeFormatPartTypes, number>> = {};
    const start = quarter * 15 * MINUTE;
    for (const { type, value } of numbers.formatToParts(start)) all[type] = Number(value);
    const shown = Date.UTC(all.year ?? 0, (all.month ?? 1) - 1, all.day ?? 1, all.hour ?? 0, all.minute ?? 0, all.second ?? 0);
    if (quarters.size > 50_000) quarters.clear();
    quarters.set(quarter, shown - start);
    return shown - start;
  };
  const made: ZoneClock = {
    name,
    toClock: (moment) => moment + ahead(moment),
    toMoment: (clock) => {
      const before = ahead(clock - DAY);
      const after = ahead(clock + DAY);
      const early = clock - before;
      if (early + ahead(early) === clock) return early;
      const late = clock - after;
      return late + ahead(late) === clock ? late : early;
    },
  };
  clocks.set(name, made);
  return made;
}

/** `2026-12-24T09:30`, for an action. */
export const toLocal = (clock: number): string => new Date(clock).toISOString().slice(0, 16);

export const isZone = (name: string): boolean => {
  try {
    new Intl.DateTimeFormat('en', { timeZone: name });
    return true;
  } catch {
    return false;
  }
};
