// Makes one table for docs/SPEED.md out of what two machines measured, with the
// people next to each other:
//
//   node packages/speed/src/page.ts linux/speed.json mac/speed.json

import { readFileSync } from 'node:fs';
import { at, over, type Row, shown } from './numbers.ts';

/** The usual time, the slowest 1% and the first time, as short as it gets. */
function cell(row: Row | undefined): string {
  if (!row) return '';
  if (row.failed !== undefined) return 'failed';
  const times = `${shown(at(row.times, 0.5))} / ${shown(at(row.times, 0.99))}`;
  const all = row.first === undefined ? times : `${times} / ${shown(row.first)}`;
  return over(row) > 1 ? `**${all}**` : all;
}

export function page(machines: readonly (readonly Row[])[]): string {
  const [first = []] = machines;
  // What was measured for several people is one line.
  const lines = new Map<string, { what: string; size: string; who: Set<string> }>();
  for (const { what, size, who } of first) {
    const line = lines.get(what) ?? { what, size, who: new Set<string>() };
    line.who.add(who);
    lines.set(what, line);
  }
  const main = (who: string) => (who === 'Vera' || who === 'Noor' ? who : 'Dana');
  const people = ['Dana', 'Vera', 'Noor'];
  const out = [...lines.values()].map(({ what, size }) => {
    const cells = machines.flatMap((rows) => people.map((who) => cell(rows.find((row) => row.what === what && main(row.who) === who))));
    return `| ${what} | ${size.replace(/, (Dana|Vera) listens/, '')} | ${cells.join(' | ')} |`;
  });
  const names = machines.flatMap((_, n) => people.map((who) => `${who}, ${['Linux', 'Mac'][n]}`));
  return [`| What | Size | ${names.join(' | ')} |`, `| --- | --- | ${names.map(() => '---').join(' | ')} |`, ...out].join('\n');
}

const files = process.argv.slice(2);
if (import.meta.main && files.length > 0) {
  console.log(page(files.map((file) => (JSON.parse(readFileSync(file, 'utf8')) as { rows: Row[] }).rows)));
}
