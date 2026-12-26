// Days and times for an app, in the zone of whoever looks. Without `Intl`,
// because the server that tries an app has none.

const DAYS = ['Sun', 'Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat'];
const MONTHS = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];
const two = (n: number): string => String(n).padStart(2, '0');

/** `2026-12-24`, and with a number that many days later or earlier. */
export function today(more = 0): string {
  const now = new Date();
  return dayOf(new Date(now.getFullYear(), now.getMonth(), now.getDate() + more));
}
const dayOf = (at: Date): string => `${at.getFullYear()}-${two(at.getMonth() + 1)}-${two(at.getDate())}`;

/** A moment as it comes: milliseconds, a day, or a time written out. */
function read(at: unknown): Date | undefined {
  if (typeof at === 'string' && /^\d{4}-\d\d-\d\d$/.test(at)) {
    const [year, month, date] = at.split('-').map(Number) as [number, number, number];
    return new Date(year, month - 1, date);
  }
  const date = at instanceof Date ? at : typeof at === 'number' || typeof at === 'string' ? new Date(at) : undefined;
  return date && !Number.isNaN(date.getTime()) ? date : undefined;
}

/** `Today`, `Tomorrow`, `Thu 24 Dec`, and with the year if it is another one. */
export function day(at: unknown): string {
  const date = read(at);
  if (!date) return '';
  const is = dayOf(date);
  for (const [more, word] of [[0, 'Today'], [1, 'Tomorrow'], [-1, 'Yesterday']] as const) if (is === today(more)) return word;
  const year = date.getFullYear() === new Date().getFullYear() ? '' : ` ${date.getFullYear()}`;
  return `${DAYS[date.getDay()]} ${date.getDate()} ${MONTHS[date.getMonth()]}${year}`;
}

/** `09:30`. Nothing for a whole day. */
export function clock(at: unknown): string {
  if (typeof at === 'string' && !at.includes('T')) return '';
  const date = read(at);
  return date ? `${two(date.getHours())}:${two(date.getMinutes())}` : '';
}
