// Where an answer is below its form, and what it says in a few words. The names are
// made the same way as in `answers.rs`.

import type { NodeRecord } from '@node-black/client';
import { askedOf, type Choice, filesOf, isEmpty, type Question, type Sent } from './model.ts';

export const codeOf = (answer: NodeRecord): string => Number(answer.fields.at ?? 0).toString(36);
export const titleOf = (answer: NodeRecord): string => (typeof answer.fields.label === 'string' && answer.fields.label) || 'Answer';
/** Its path below the form. */
export const pathOf = (answer: NodeRecord): string => `${titleOf(answer)} ${codeOf(answer)}`;
/** The number of an answer from the start of a path, or null. */
export function numberIn(path: string): number | null {
  const code = path.split('/')[0]?.split(' ').at(-1) ?? '';
  return /^[0-9a-z]+$/.test(code) ? Number.parseInt(code, 36) : null;
}

/** The files in an answer, each with a name no other one there has. */
export function namedFiles(answer: NodeRecord): readonly (Sent & { free: string })[] {
  const out: (Sent & { free: string })[] = [];
  const taken = (name: string) => out.some((one) => one.free.toLowerCase() === name.toLowerCase());
  for (const file of filesOf(answer)) {
    let free = file.name;
    for (let n = 2; taken(free); n += 1) free = `${n} ${file.name}`;
    out.push({ ...file, free });
  }
  return out;
}

export interface Says {
  weekday: (at: number) => string;
  clock: (at: number) => string;
  fromDate: (day: string) => number | null;
}
const choice = (options: readonly Choice[] | undefined, id: unknown): string => options?.find((one) => one.id === id)?.name ?? String(id);

/** What somebody answered, as one text. */
export function inWords({ type, options }: Question, value: unknown, { weekday, clock, fromDate }: Says): string {
  if (isEmpty(value)) return '';
  switch (type) {
    case 'yes_no': return value === true ? 'Yes' : 'No';
    case 'one_of': return choice(options, value);
    case 'several_of': return (value as unknown[]).map((one) => choice(options, one)).join(', ');
    case 'files': return (value as Sent[]).map((one) => one.name).join(', ');
    case 'date': { const at = fromDate(String(value)); return at === null ? String(value) : weekday(at); }
    case 'time': return `${weekday(Number(value))}, ${clock(Number(value))}`;
    case 'number': return Number(value).toLocaleString('en', { maximumFractionDigits: 10 });
    default: return String(value);
  }
}

/** The first two things it says besides what it is called. */
export function gist(answer: NodeRecord, says: Says): string {
  const values = answer.fields.values as Readonly<Record<string, unknown>> | undefined;
  const all = askedOf(answer).filter((one) => one.type !== 'node').map((one) => inWords(one, values?.[one.id], says)).filter((one) => one !== '' && one !== titleOf(answer));
  return all.slice(0, 3).join(' · ');
}
