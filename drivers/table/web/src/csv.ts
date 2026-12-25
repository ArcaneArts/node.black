// A CSV file on its way into a table: its text, and what becomes of each column.
// The driver guesses, and people have the last word.

import type { Field, FieldType } from './model.ts';
import { TYPES } from './setup.ts';

/** What the driver says about one column of the file. */
export interface Guessed {
  name: string;
  type: FieldType;
  examples: readonly string[];
  filled: number;
  /** The column of the table it goes into. */
  field?: string;
  [more: string]: unknown;
}
export interface Looked { columns: readonly Guessed[]; rows: number }

/** The text of a file. Excel on Windows does not always write UTF-8, and then
 * every second word would be broken. */
export function textOf(bytes: Uint8Array): string {
  const wide = bytes[0] === 0xff && bytes[1] === 0xfe ? 'utf-16le' : bytes[0] === 0xfe && bytes[1] === 0xff ? 'utf-16be' : undefined;
  if (wide) return new TextDecoder(wide).decode(bytes);
  try {
    return new TextDecoder('utf-8', { fatal: true }).decode(bytes);
  } catch {
    return new TextDecoder('windows-1252').decode(bytes);
  }
}

/** Types a new column can have right away. The others need more than a text. */
const NEW: readonly FieldType[] = ['text', 'long_text', 'number', 'money', 'percent', 'date', 'person', 'status', 'one_of', 'several_of', 'checkbox', 'progress', 'rating', 'web', 'email', 'phone'];

export interface Target { id: string; name: string; group: string }
/** Where a column of the file can go: nowhere, into one that is there, or into a
 * new one. */
export function targetsIn(fields: readonly Field[], may: (field: Field) => boolean): Target[] {
  const status = fields.some((one) => one.type === 'status');
  return [
    { id: 'skip', name: 'Leave out', group: '' },
    ...fields.filter(may).map((one) => ({ id: `field ${one.id}`, name: one.name, group: 'Into a column' })),
    // A table has one status.
    ...NEW.filter((one) => one !== 'status' || !status).map((one) => ({ id: `type ${one}`, name: TYPES[one].name, group: 'As a new column' })),
  ];
}
export const targetOf = ({ field, type }: Guessed): string => (field ? `field ${field}` : `type ${type}`);

/** The columns for the driver, with what people chose for each. */
export function columnsFrom(guessed: readonly Guessed[], chosen: Readonly<Record<number, string>>): Record<string, unknown>[] {
  return guessed.map((one, i) => {
    const [what, id = ''] = (chosen[i] ?? targetOf(one)).split(/ (.*)/);
    const { examples: _, filled: __, field: ___, type, ...hints } = one;
    if (what === 'skip') return { name: one.name, skip: true };
    // How its days and commas are written stays true, wherever it goes.
    return what === 'field' ? { ...hints, field: id } : { ...hints, type: id || type };
  });
}

/** Two columns of the file that go into the same one of the table. */
export function twice(columns: readonly Record<string, unknown>[]): string | undefined {
  const seen = new Set<unknown>();
  for (const { field } of columns) {
    if (field === undefined) continue;
    if (seen.has(field)) return String(field);
    seen.add(field);
  }
  return undefined;
}
