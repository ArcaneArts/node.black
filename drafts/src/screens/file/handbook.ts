// A file that two people have been changing for almost three years, to see what
// hundreds of versions do to the history.

import { daysAgo } from '../../data/time.ts';
import type { Version } from './data.ts';

const COUNT = 342;

/** Each line, and the values its blank has had. */
const LINES: [section: string, line: string, values?: string[]][] = [
  ['', 'How we do things. If something here is wrong, fix it. You do not need to ask.'],
  ['Boats', 'Whoever takes the boat out writes it down before leaving, not after.'],
  ['Boats', '- The small boat takes _ people. The big one takes nine.', ['three', 'four', 'five', 'four adults or five']],
  ['Boats', '- Fill the tank when it drops below _.', ['a half', 'a third', 'a quarter']],
  ['Boats', '- The spare key hangs on hook _.', ['2', '7', '11', '4']],
  ['Weather', 'We close the harbor at wind force _. Below that it is up to whoever is on duty.', ['7', '6', '5', '6 in winter and 7 in summer']],
  ['Weather', '- Look at the flag, then at the forecast. If they disagree, believe the flag.'],
  ['Weather', '- Ring everyone who has a booking at least _ before it starts.', ['an hour', 'two hours', 'three hours']],
  ['Bookings', 'A booking is _ long. People who want longer book twice.', ['two hours', 'three hours', 'half a day']],
  ['Bookings', '- Cancelling is free until _.', ['noon', 'the evening before', 'the day before']],
  ['Bookings', '- If two people have the same slot, the one who paid first gets the boat.'],
  ['Bookings', '- Somebody answers the phone from _ to 17:00.', ['8:00', '9:00', '8:30', '10:00']],
  ['The boathouse', 'The last person out locks both doors. The lower one sticks, so lift it.'],
  ['The boathouse', '- The heating stays at _ degrees when nobody is in.', ['12', '14', '11', '13']],
  ['The boathouse', '- Wet ropes go on the _, never in the cupboard.', ['rail', 'hooks', 'north wall']],
  ['The boathouse', '- The bins go out on _.', ['Monday', 'Tuesday', 'Thursday']],
  ['Money', 'Dana sends the invoices on the _ of the month.', ['1st', '3rd', '5th', 'last day']],
  ['Money', '- Buy what you need below _ and send the receipt after. Ask first above that.', ['40', '60', '75', '100']],
  ['When something breaks', 'Write down what happened while you still remember it. Nobody gets in trouble for a broken oar.'],
  ['When something breaks', '- Boats go to the yard across the water. Tell them _ before.', ['a day', 'two days', 'a week']],
];

function numbers(seed: number) {
  let n = seed;
  return () => {
    n = (Math.imul(n, 1_103_515_245) + 12_345) >>> 0;
    return (n >>> 8) / 0xffffff;
  };
}

/** One change each: a new line, or a new value in an old one. */
const CHANGES: { line: number; fresh: boolean }[] = [];
{
  const next = numbers(11);
  let known = 2;
  CHANGES.push({ line: 0, fresh: true }, { line: 1, fresh: true });
  while (CHANGES.length < COUNT) {
    const add = known < LINES.length && next() < 0.11;
    if (add) CHANGES.push({ line: known++, fresh: true });
    else {
      const open = LINES.flatMap(([, , values], i) => (values && i < known ? [i] : []));
      const line = open[Math.floor(next() * open.length)];
      if (line === undefined) CHANGES.push({ line: known++, fresh: true });
      else CHANGES.push({ line, fresh: false });
    }
  }
}

function textAt(version: number): string {
  const values = new Map<number, number>();
  for (const { line, fresh } of CHANGES.slice(0, version + 1)) values.set(line, fresh ? 0 : (values.get(line) ?? 0) + 1);
  let section = '';
  let out = '# Handbook\n';
  LINES.forEach(([where, line, choices], i) => {
    const value = values.get(i);
    if (value === undefined) return;
    if (where !== section) out += `\n## ${where}\n`;
    section = where;
    out += `${line.startsWith('- ') ? '' : '\n'}${line.replace('_', choices?.[value % choices.length] ?? '')}\n`;
  });
  return out;
}

const FIRST = daysAgo(1025);
const LAST = daysAgo(5);

export const HANDBOOK: Version[] = (() => {
  const next = numbers(5);
  const when = Array.from({ length: COUNT }, () => next()).sort((a, b) => a - b);
  return CHANGES.map(({ line, fresh }, i): Version => {
    const section = LINES[line]?.[0];
    return {
      by: i === COUNT - 1 || next() < 0.6 ? 'dana' : 'sam',
      at: i === 0 ? FIRST : i === COUNT - 1 ? LAST : FIRST + (when[i] ?? 0) * (LAST - FIRST),
      did: i === 0 ? 'added it' : `${fresh ? 'added to' : 'changed'} "${section}"`,
      much: fresh ? 0.5 + next() * 0.5 : 0.08 + next() * 0.25,
      text: () => textAt(i),
    };
  });
})();
