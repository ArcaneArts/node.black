// The input of an action as a form in which every text can have values in it, and
// back again.

import type { ActionDef, FieldDef, Holds } from '@node-black/client';
import type { Field, Value, Values } from '@node-black/ui';
import type { Put } from './values.ts';

const EXAMPLE: Partial<Record<string, string>> = { date: '2026-12-24', number: '12' };
const isFile = (holds: Holds): boolean => holds === 'blob' || (typeof holds === 'object' && 'many' in holds && holds.many === 'blob');
const isPick = (holds: Holds): boolean => typeof holds === 'object' && ('one_of' in holds || (typeof holds.many === 'object' && 'one_of' in holds.many));
const isPerson = (holds: Holds): boolean => holds === 'user' || (typeof holds === 'object' && 'many' in holds && holds.many === 'user');
const open = (value: unknown): boolean => JSON.stringify(value ?? '').includes('{');

/** How a field is asked for. What can only be one of a few stays a choice, a
 * person stays a person, and everything else is a text with values in it. */
function asks(def: FieldDef, value: unknown): 'pick' | 'yes' | 'person' | 'file' | 'text' | 'not' {
  if (isFile(def.holds)) return 'file';
  if (def.holds === 'any' || def.holds === 'secret') return 'not';
  if (isPick(def.holds) && !open(value)) return 'pick';
  if (def.holds === 'bool') return 'yes';
  if (isPerson(def.holds) && !open(value)) return 'person';
  return 'text';
}

const FILES = 'Add the files that came with what started it';

/** How many inputs are in sight before somebody asks for all of them. */
const FEW = 6;
const MORE = '_more';

/** The fields to ask for. What only a program can write is left out, and stays as
 * it is. `files` says whether something with files started it. */
export function fieldsOf(action: Pick<ActionDef, 'input'>, input: Readonly<Record<string, unknown>>, puts: readonly Put[], people: readonly string[], files: boolean): Field[] {
  const all = action.input.flatMap((def): Field[] => {
    const { id, required } = def;
    // `Repeats: daily, weekly` is a name, and what can be said.
    const [name = '', help] = def.name.replace(', in Markdown', '').split(': ', 2);
    switch (asks(def, input[id])) {
      case 'not': return [];
      case 'file': return files || input[id] ? [{ id, name, holds: 'bool', help: FILES }] : [];
      case 'yes': return [{ id, name, holds: 'bool' }];
      case 'pick': return [{ id, name, holds: def.holds, required }];
      case 'person': return [{ id, name, holds: def.holds, required, people }];
      case 'text': return [{ id, name, help, holds: 'text', required, puts, long: /Markdown/.test(def.name), example: typeof def.holds === 'string' ? EXAMPLE[def.holds] : undefined }];
    }
  });
  // An action can ask for a lot that hardly anybody needs. What has a value, or
  // has to have one, is always there.
  const needed = (one: Field) => one.required || input[one.id] !== undefined;
  let room = FEW - all.filter(needed).length;
  const shown = all.map((one) => needed(one) || room-- > 0);
  if (shown.every(Boolean)) return all;
  return [
    ...all.filter((_, i) => shown[i]),
    { id: MORE, name: 'Show everything it can take', holds: 'bool' },
    ...all.filter((_, i) => !shown[i]).map((one): Field => ({ ...one, when: (now) => now[MORE] === true })),
  ];
}

const plain = (value: unknown): Value => (value === undefined || value === null ? null : typeof value === 'object' ? (Array.isArray(value) ? value.join(', ') : JSON.stringify(value)) : (value as Value));

/** What the form begins with. */
export const startOf = (action: Pick<ActionDef, 'input'>, input: Readonly<Record<string, unknown>>): Values => Object.fromEntries(action.input.flatMap((def): [string, Value][] => {
  const value = input[def.id];
  if (value === undefined) return [];
  switch (asks(def, value)) {
    case 'not': return [];
    case 'file': return [[def.id, true]];
    case 'yes': return [[def.id, value === true]];
    case 'pick':
    case 'person': return [[def.id, value as Value]];
    case 'text': return [[def.id, plain(value)]];
  }
}));

/** What the form gives, as the input of the step. */
export function inputOf(action: Pick<ActionDef, 'input'>, before: Readonly<Record<string, unknown>>, values: Values): Record<string, unknown> {
  const out: Record<string, unknown> = {};
  for (const def of action.input) {
    const value = values[def.id];
    const many = typeof def.holds === 'object' && 'many' in def.holds;
    switch (asks(def, before[def.id])) {
      case 'not':
        if (before[def.id] !== undefined) out[def.id] = before[def.id];
        break;
      case 'file':
        if (value === true) out[def.id] = many ? { files: '{start.attached}' } : { file: '{start.attached.0}' };
        break;
      default:
        if (value !== undefined && value !== null && value !== '' && !(Array.isArray(value) && value.length === 0) && value !== false) out[def.id] = value;
    }
  }
  return out;
}
