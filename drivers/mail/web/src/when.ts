// Moments people mean when they put something off, on their own clock.

import type { Words } from '@node-black/ui';

const HOUR = 3_600_000;

/** An hour of today, or of so many days from now. */
export function hourOf(words: Pick<Words, 'midnight'>, now: number, day: number, hour: number): number {
  // From noon, a day more is the next day even where the clocks change.
  const midnight = words.midnight(words.midnight(now) + 12 * HOUR + day * 24 * HOUR);
  return midnight + hour * HOUR;
}

/** This evening, tomorrow, the weekend, next week. */
export function soon(words: Pick<Words, 'midnight' | 'date'>, now: number): { name: string; at: number }[] {
  const weekday = new Date(`${words.date(now)}T12:00:00Z`).getUTCDay();
  const until = (day: number) => ((day - weekday + 7) % 7) || 7;
  const all = [
    { name: 'In 2 hours', at: now + 2 * HOUR },
    { name: 'This evening', at: hourOf(words, now, 0, 18) },
    { name: 'Tomorrow', at: hourOf(words, now, 1, 8) },
    { name: 'On the weekend', at: hourOf(words, now, until(6), 9) },
    { name: 'Next week', at: hourOf(words, now, until(1), 8) },
  ];
  return all.filter((one) => one.at > now + HOUR / 2);
}
