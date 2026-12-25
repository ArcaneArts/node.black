// What a cell says in words: on the screen, to a screen reader, and to Excel
// when it is copied.

import type { Words } from '@node-black/ui';
import { choiceOf } from './change.ts';
import type { Field, Row, Value } from './model.ts';

export interface Names {
  person: (id: string) => string;
  /** What a row or a node is called. Null if it cannot be opened, undefined if
   * nobody asked yet. */
  title: (ref: string) => string | null | undefined;
  words: Words;
}

export const listOf = (value: Value): readonly string[] =>
  Array.isArray(value) ? value.map((one: unknown) => (typeof one === 'string' ? one : String((one as { blob?: unknown }).blob ?? ''))) : typeof value === 'string' && value !== '' ? [value] : [];

const formats = new Map<string, Intl.NumberFormat>();
function format(key: string, options: Intl.NumberFormatOptions): Intl.NumberFormat {
  const known = formats.get(key) ?? new Intl.NumberFormat('en', options);
  formats.set(key, known);
  return known;
}

/** A number the way its column shows it. */
export function sayNumber(field: Field, value: number, as: string = field.show || field.type): string {
  const digits = field.digits === undefined ? undefined : { minimumFractionDigits: field.digits, maximumFractionDigits: field.digits };
  if (as === 'money') {
    // Not every currency has a sign, and a wrong one must not hide the number.
    if (/^[A-Z]{3}$/.test(field.currency)) return format(`m${field.currency}${field.digits}`, { style: 'currency', currency: field.currency, ...digits }).format(value);
    return format(`m${field.digits}`, digits ?? { minimumFractionDigits: 2, maximumFractionDigits: 2 }).format(value);
  }
  if (as === 'percent') return format(`p${field.digits}`, { style: 'percent', ...(digits ?? { maximumFractionDigits: 2 }) }).format(value);
  return format(`n${field.digits}`, digits ?? { maximumFractionDigits: 6 }).format(value);
}

/** A day or a moment. What somebody typed and the driver did not read yet is
 * shown as it is. */
export function sayDate(value: Value, { fromDate, day, moment }: Words): string {
  if (typeof value === 'number') return moment(value);
  if (typeof value !== 'string') return '';
  const at = fromDate(value);
  return at === null ? value : day(at);
}

const people = (field: Field): boolean => ['person', 'made_by', 'changed_by'].includes(field.type);
export const isDate = (field: Field): boolean => ['date', 'made_at', 'changed_at'].includes(field.type) || (field.type === 'formula' || field.type === 'rollup') && ['date', 'time'].includes(field.gives);
export const isPeople = people;

/** What is in a cell, in words. Empty for nothing. */
export function say(field: Field, row: Row, names: Names): string {
  const value = row.values[field.id];
  if (value === null || value === undefined) return '';
  if (people(field)) return listOf(value).map(names.person).join(', ');
  switch (field.type) {
    case 'status': case 'one_of': return choiceOf(field, value)?.name ?? String(value);
    case 'several_of': return listOf(value).map((id) => choiceOf(field, id)?.name ?? id).join(', ');
    case 'checkbox': return value === true ? 'Yes' : '';
    // Its name is not known here. The ref leads there from anywhere.
    case 'link': return listOf(value).join(', ');
    case 'relation': return listOf(value).map((ref) => names.title(ref) ?? 'No access').join(', ');
    case 'files': return listOf(value).map((id) => (row.values[`${field.id}__about`] as Record<string, { name?: string }> | undefined)?.[id]?.name ?? 'File').join(', ');
    case 'progress': return typeof value === 'number' ? `${sayNumber(field, value, 'number')}%` : String(value);
    case 'counter': return `${field.prefix}${String(value)}`;
    default: break;
  }
  if (isDate(field)) {
    const end = row.values[`${field.id}__end`];
    const from = sayDate(value, names.words);
    return end === undefined || end === null || end === value ? from : `${from} to ${sayDate(end, names.words)}`;
  }
  if (typeof value === 'number') return sayNumber(field, value);
  if (typeof value === 'boolean') return value ? 'Yes' : 'No';
  if (Array.isArray(value)) return value.map((one: unknown) => (typeof one === 'number' ? sayNumber(field, one) : String(one))).join(', ');
  return String(value);
}

const two = (n: number): string => String(n).padStart(2, '0');

/** The same for another program: numbers without signs, and days that every
 * spreadsheet reads. */
export function sayPlain(field: Field, row: Row, names: Names): string {
  const value = row.values[field.id];
  const plainDate = (one: Value): string => {
    if (typeof one !== 'number') return typeof one === 'string' ? one : '';
    const { date, clock, midnight } = names.words;
    const minutes = Math.round((one - midnight(one)) / 60_000);
    // An hour is missing or twice there when the clocks change.
    return /^\d/.test(clock(one)) ? `${date(one)} ${two(Math.floor(minutes / 60))}:${two(minutes % 60)}` : date(one);
  };
  if (value === null || value === undefined) return '';
  if (isDate(field)) {
    const end = row.values[`${field.id}__end`];
    return end === undefined || end === null ? plainDate(value) : `${plainDate(value)} to ${plainDate(end)}`;
  }
  if (typeof value === 'number' && field.type !== 'counter') return String(value);
  return say(field, row, names);
}

/** What is put into the field when somebody begins to change a cell. */
export function sayToEdit(field: Field, row: Row, names: Names): string {
  const value = row.values[field.id];
  if (value === null || value === undefined) return '';
  if (field.type === 'percent' && typeof value === 'number') return `${Number((value * 100).toFixed(8))}%`;
  if (typeof value === 'number' && !isDate(field)) return String(value);
  return isDate(field) ? sayPlain(field, row, names) : say(field, row, names);
}
