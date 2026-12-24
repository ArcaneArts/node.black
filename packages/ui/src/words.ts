// Times, sizes and counts, always said the same way.

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;

export interface Clock {
  now: () => number;
  /** Such as `Europe/Berlin`. The system's own if left out. */
  timeZone?: string | undefined;
  /** 3:00 pm instead of 15:00. What the system does if left out. */
  hour12?: boolean | undefined;
}

export interface Words {
  /** Short enough for a column: `3 min ago`, `yesterday`, `in 2 days`, `6 Aug`. */
  ago: (at: number) => string;
  /** `6 Aug`, with the year only when it is not this one. */
  day: (at: number) => string;
  /** `Thu 24 Dec` */
  weekday: (at: number) => string;
  /** `15:00` */
  clock: (at: number) => string;
  /** `Today`, `Yesterday`, `Tomorrow`, or the weekday and date. */
  heading: (at: number) => string;
  /** `6 Aug, 15:00` */
  moment: (at: number) => string;
  /** The midnight a moment belongs to, for grouping by day. */
  midnight: (at: number) => number;
  /** A day with no time, the way fields hold one: `2026-12-24`. */
  date: (at: number) => string;
  /** The first moment of such a day here, or null if it is not one. */
  fromDate: (date: string) => number | null;
}

const systemHour12 = () => new Intl.DateTimeFormat(undefined, { hour: 'numeric' }).resolvedOptions().hour12 ?? false;

export function wordsFor({ now, timeZone, hour12 = systemHour12() }: Clock): Words {
  const parts = new Intl.DateTimeFormat('en-GB', { timeZone, year: 'numeric', month: 'short', day: 'numeric', weekday: 'short' });
  const numbers = new Intl.DateTimeFormat('en-GB', { timeZone, year: 'numeric', month: 'numeric', day: 'numeric', hour: 'numeric', minute: 'numeric', second: 'numeric', hourCycle: 'h23' });
  const time = new Intl.DateTimeFormat(hour12 ? 'en-US' : 'en-GB', { timeZone, hour: 'numeric', minute: '2-digit', hour12 });
  const read = (at: number) => {
    const all: Partial<Record<Intl.DateTimeFormatPartTypes, string>> = {};
    for (const { type, value } of parts.formatToParts(at)) all[type] = value;
    return { day: all.day ?? '', month: (all.month ?? '').slice(0, 3), year: all.year ?? '', weekday: all.weekday ?? '' };
  };
  /** The calendar date as a number of days, so two dates can be subtracted. */
  const dayNumber = (at: number) => {
    const all: Partial<Record<Intl.DateTimeFormatPartTypes, number>> = {};
    for (const { type, value } of numbers.formatToParts(at)) all[type] = Number(value);
    return Date.UTC(all.year ?? 0, (all.month ?? 1) - 1, all.day ?? 1) / DAY;
  };
  const midnight = (at: number) => {
    const all: Partial<Record<Intl.DateTimeFormatPartTypes, number>> = {};
    for (const { type, value } of numbers.formatToParts(at)) all[type] = Number(value);
    const guess = at - (((all.hour ?? 0) * 60 + (all.minute ?? 0)) * 60 + (all.second ?? 0)) * 1000 - (((at % 1000) + 1000) % 1000);
    // The night the clocks change is an hour longer or shorter.
    if (dayNumber(guess) < dayNumber(at)) return guess + HOUR;
    return dayNumber(guess - HOUR) === dayNumber(at) ? guess - HOUR : guess;
  };
  const day = (at: number) => {
    const { day: date, month, year } = read(at);
    return year === read(now()).year ? `${date} ${month}` : `${date} ${month} ${year}`;
  };
  const weekday = (at: number) => `${read(at).weekday} ${day(at)}`;
  const clock = (at: number) => time.format(at).replace(/^0(\d)/, '$1').replace(/\s?([AP])M$/, (_, half: string) => ` ${half.toLowerCase()}m`);
  const date = (at: number) => new Date(dayNumber(at) * DAY).toISOString().slice(0, 10);
  return {
    day,
    weekday,
    clock,
    midnight,
    date,
    fromDate: (text) => {
      const start = /^\d{4}-\d{2}-\d{2}$/.test(text) ? Date.parse(text) : Number.NaN;
      if (Number.isNaN(start)) return null;
      // Noon here may be the day before or after, depending on the place.
      const inside = [12, 0, 24].map((hours) => start + hours * HOUR).find((at) => date(at) === text);
      return inside === undefined ? null : midnight(inside);
    },
    moment: (at) => `${day(at)}, ${clock(at)}`,
    heading: (at) => {
      const days = dayNumber(at) - dayNumber(now());
      return days === 0 ? 'Today' : days === -1 ? 'Yesterday' : days === 1 ? 'Tomorrow' : weekday(at);
    },
    ago: (at) => {
      const gone = now() - at;
      const far = Math.abs(gone);
      if (far < MINUTE) return 'just now';
      const say = (n: number, unit: string) => (gone > 0 ? `${n} ${unit} ago` : `in ${n} ${unit}`);
      if (far < HOUR) return say(Math.floor(far / MINUTE), 'min');
      if (far < DAY) return say(Math.floor(far / HOUR), 'h');
      const days = Math.abs(dayNumber(now()) - dayNumber(at));
      if (days <= 1) return gone > 0 ? 'yesterday' : 'tomorrow';
      return days < 7 ? say(days, 'days') : day(at);
    },
  };
}

/** `8.4 MB`. Counts in thousands, as Finder does. */
export function size(bytes: number): string {
  if (bytes < 1000) return `${bytes} B`;
  let n = bytes;
  let unit = 'B';
  for (const next of ['KB', 'MB', 'GB', 'TB', 'PB']) {
    if (n < 1000) break;
    n /= 1000;
    unit = next;
  }
  return `${n < 9.95 ? n.toFixed(1) : Math.round(n)} ${unit}`;
}

/** `1 thing`, `50,000 things` */
export const count = (n: number, one: string, many = `${one}s`): string => `${n.toLocaleString('en')} ${n === 1 ? one : many}`;

const AND = new Intl.ListFormat('en', { type: 'conjunction' });
const OR = new Intl.ListFormat('en', { type: 'disjunction' });

/** `Dana, Sam, and 3 others` */
export function listed(names: readonly string[], { most = 6, or = false }: { most?: number; or?: boolean } = {}): string {
  const all = names.length > most ? [...names.slice(0, Math.max(1, most - 2)), `${names.length - Math.max(1, most - 2)} others`] : names;
  return (or ? OR : AND).format(all);
}

/** For a path in a command. */
export const quoted = (path: string): string => (/[\s,'"$`\\]/.test(path) ? `"${path.replace(/(["$`\\])/g, '\\$1')}"` : path);

/** `9`, `9:30`, `930`, `3pm` as minutes after midnight, or null. */
export function readClock(text: string): number | null {
  const found = /^\s*(\d{1,2})(?:[:.h]?(\d{2}))?\s*([ap])?\.?m?\.?\s*$/i.exec(text);
  if (!found) return null;
  const half = found[3]?.toLowerCase();
  let hour = Number(found[1]);
  const minute = Number(found[2] ?? 0);
  if (half && (hour < 1 || hour > 12)) return null;
  if (half) hour = (hour % 12) + (half === 'p' ? 12 : 0);
  return hour > 23 || minute > 59 ? null : hour * 60 + minute;
}
