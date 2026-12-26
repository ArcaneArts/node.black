// From questions to the fields of a `Form`, and from what somebody typed to what
// is sent. The same for people with an account and for those with only a link.

import { type Client, Problem } from '@node-black/client';
import type { Field, Value, Values } from '@node-black/ui';
import { type Answers, askedNow, given, isEmpty, type Question, type Sent } from './model.ts';

/** What there is to choose from, by the kind a question asks for. Only what
 * whoever fills it in can open. */
export type Choosable = ReadonlyMap<string, readonly { ref: string; name: string; note?: string }[]>;

/** Files that are on the server already, such as those of an answer that somebody
 * goes on with. In a form they look like any other file. */
const there = new WeakMap<File, string>();
export function fileThere({ blob, name }: Sent): File {
  const file = new File([], name);
  there.set(file, blob);
  return file;
}

const HOLDS: Readonly<Record<Question['type'], (one: Question) => Field['holds']>> = {
  text: () => 'text', long_text: () => 'text', number: () => 'number', date: () => 'date', time: () => 'time',
  yes_no: () => ({ one_of: ['yes', 'no'] }),
  one_of: (one) => ({ one_of: (one.options ?? []).map(({ id }) => id) }),
  several_of: (one) => ({ many: { one_of: (one.options ?? []).map(({ id }) => id) } }),
  files: () => ({ many: 'blob' }), node: () => ({ one_of: [] }),
};

/** What stands in the form, as the driver knows it. Files are looked at later. */
export const answersIn = (all: readonly Question[], values: Values): Answers => Object.fromEntries(all.map(({ id, type }) => [id, type === 'yes_no' ? (values[id] === 'yes' ? true : values[id] === 'no' ? false : undefined) : values[id]]));

/** What somebody sent before, back in the form. */
export const valuesFrom = (all: readonly Question[], answers: Answers): Values => Object.fromEntries(all.flatMap(({ id, type }): [string, Value][] => {
  const value = answers[id];
  if (isEmpty(value)) return [];
  if (type === 'yes_no') return [[id, value === true ? 'yes' : 'no']];
  if (type === 'files') return [[id, (value as Sent[]).map(fileThere)]];
  return [[id, value as Value]];
}));

/** The fields for what is asked right now. */
export function fieldsFor(all: readonly Question[], values: Values, choosable?: Choosable): Field[] {
  return askedNow(all, answersIn(all, values)).map(({ question, needed }): Field => {
    const { id, label, type, help, options, kind = '' } = question;
    if (type === 'node') {
      const there = choosable?.get(kind) ?? [];
      return { id, name: label, holds: { one_of: there.map((one) => one.ref) }, required: needed, ...(help && { help }), options: Object.fromEntries(there.map(({ ref, name, note }) => [ref, { name, ...(note && { note }) }])) };
    }
    return {
      id, name: label, holds: HOLDS[type](question), required: needed, ...(help && { help }), ...(type === 'long_text' && { long: true }),
      ...(type === 'yes_no' && { options: { yes: { name: 'Yes' }, no: { name: 'No' } } }),
      ...(options && { options: Object.fromEntries(options.map((one) => [one.id, { name: one.name }])) }),
    };
  });
}

export interface Filled {
  answer: string;
  /** Until when it can be changed. */
  until: number;
  thanks: string;
  /** Only for somebody without an account. */
  key?: string;
  /** What was sent, for going on with it. */
  values: Answers;
}

/** Sends the files first, and then the answer. Gives what is wrong, by question.
 * `most` is how large a file can be, in bytes, for somebody with only a link. */
export async function send(client: Client, ref: string, all: readonly Question[], values: Values, before?: { answer: string; key?: string | undefined }, most = Number.POSITIVE_INFINITY): Promise<Filled | Readonly<Record<string, string>>> {
  const said = given(all, answersIn(all, values));
  const files: string[] = [];
  const out: Record<string, unknown> = {};
  for (const [id, value] of Object.entries(said)) {
    if (all.find((one) => one.id === id)?.type !== 'files') {
      out[id] = value;
      continue;
    }
    const large = (value as File[]).find((one) => one.size > most);
    if (large) return { [id]: `${large.name} is too large. A file can have ${Math.floor(most / 1024 / 1024)} MB at most` };
    const sent: Sent[] = [];
    for (const file of value as File[]) {
      let blob = there.get(file);
      if (!blob) {
        try {
          ({ id: blob } = await client.do('upload', { label: 'attachments' }, { bytes: file, quiet: true }).done);
        } catch (e) {
          return { [id]: `${file.name} was not sent. ${e instanceof Error ? e.message : String(e)}` };
        }
        // Trying again does not send it again.
        there.set(file, blob);
        files.push(blob);
      } else if (!before) files.push(blob);
      sent.push({ blob, name: file.name });
    }
    out[id] = sent;
  }
  try {
    const { reply } = await client.do('call', { ref: ref as `node:${string}`, action: 'fill_in', input: { values: out, ...(files.length > 0 && { files: [...new Set(files)] }), ...(before && { answer: before.answer, ...(before.key && { key: before.key }) }) } }, { quiet: true }).done;
    return { ...(reply as Omit<Filled, 'values'>), values: out };
  } catch (e) {
    if (e instanceof Problem && e.wrong.error === 'bad_input') {
      const { field, why } = e.wrong;
      // It names a question by its words, which is what a terminal shows.
      const at = all.find((one) => one.label === field || one.id === field);
      return at ? { [at.id]: why.slice(0, 1).toUpperCase() + why.slice(1) } : { '': `This was not sent: ${why}` };
    }
    return { '': e instanceof Error ? e.message : String(e) };
  }
}
export const isFilled = (got: Filled | Readonly<Record<string, string>>): got is Filled => 'answer' in got && 'until' in got;
