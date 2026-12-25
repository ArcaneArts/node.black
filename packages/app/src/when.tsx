// Asking for a moment: when to send something, or to come back to it.

import { Dialog, List, PickTime, show, type Words } from '@node-black/ui';

const HOUR = 3_600_000;

/** An hour of today, or of so many days from now. */
function hourOf(words: Pick<Words, 'midnight'>, now: number, day: number, hour: number): number {
  // From noon, a day more is the next day even where the clocks change.
  const midnight = words.midnight(words.midnight(now) + 12 * HOUR + day * 24 * HOUR);
  return midnight + hour * HOUR;
}

/** This evening, tomorrow, on Monday: what people mean when they put something
 * off, on their own clock. */
export function soon(words: Pick<Words, 'midnight' | 'date'>, now: number): { name: string; at: number }[] {
  const weekday = new Date(`${words.date(now)}T12:00:00Z`).getUTCDay();
  const all = [
    { name: 'In 20 minutes', at: now + HOUR / 3 },
    { name: 'In 2 hours', at: now + 2 * HOUR },
    { name: 'This evening', at: hourOf(words, now, 0, 18) },
    { name: 'Tomorrow morning', at: hourOf(words, now, 1, 9) },
    { name: 'On Monday', at: hourOf(words, now, ((1 - weekday + 7) % 7) || 7, 9) },
  ];
  return all.filter((one, i) => one.at > now + (i > 1 ? HOUR / 2 : 0));
}

export function askWhen({ title, words, now, onPick }: { title: string; words: Pick<Words, 'midnight' | 'date' | 'moment'>; now: number; onPick: (at: number) => void }): void {
  show((close) => {
    const pick = (at: number) => { close(); onPick(at); };
    return (
      <Dialog title={title} onClose={close}>
        <List label={title} onOpen={(one) => pick(one.at)} rows={soon(words, now).map((one) => ({ id: one.name, ...one, note: words.moment(one.at) }))} />
        <PickTime label="Another time" value={null} clock min={now} onPick={(at) => { if (at !== null && at > now) pick(at); }} />
      </Dialog>
    );
  });
}
