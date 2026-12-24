/** The drafts always think it is this moment, so pictures stay the same. */
export const NOW = Date.UTC(2026, 11, 24, 10, 40);

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;

export const minutesAgo = (n: number) => NOW - n * MINUTE;
export const hoursAgo = (n: number) => NOW - n * HOUR;
export const daysAgo = (n: number) => NOW - n * DAY;

const MONTHS = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];

/** How long ago, short enough for a column. */
export function ago(at: number): string {
  const gone = NOW - at;
  if (gone < MINUTE) return 'just now';
  if (gone < HOUR) return `${Math.floor(gone / MINUTE)} min ago`;
  if (gone < DAY) return `${Math.floor(gone / HOUR)} h ago`;
  if (gone < 2 * DAY) return 'yesterday';
  if (gone < 7 * DAY) return `${Math.floor(gone / DAY)} days ago`;
  return day(at);
}

/** A date, with the year only when it is not this one. */
export function day(at: number): string {
  const d = new Date(at);
  const short = `${d.getUTCDate()} ${MONTHS[d.getUTCMonth()] ?? ''}`;
  return d.getUTCFullYear() === 2026 ? short : `${short} ${d.getUTCFullYear()}`;
}

export function clock(at: number): string {
  const d = new Date(at);
  return `${d.getUTCHours()}:${String(d.getUTCMinutes()).padStart(2, '0')}`;
}

export function size(bytes: number): string {
  if (bytes < 1000) return `${bytes} B`;
  const units = ['KB', 'MB', 'GB', 'TB'];
  let n = bytes;
  let unit = 'B';
  for (const next of units) {
    if (n < 1000) break;
    n /= 1000;
    unit = next;
  }
  return `${n < 10 ? n.toFixed(1) : Math.round(n)} ${unit}`;
}

export const count = (n: number, one: string, many = `${one}s`) =>
  `${n.toLocaleString('en')} ${n === 1 ? one : many}`;
