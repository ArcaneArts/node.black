// A table the way screens see it: its columns, its views, and what `look`
// answers. The driver works everything out. Nothing here filters or sorts.

import type { NodeRecord } from '@node-black/client';
import type { Tint } from '@node-black/ui';

export type FieldType =
  | 'text' | 'long_text' | 'number' | 'money' | 'percent' | 'date' | 'person' | 'status' | 'one_of' | 'several_of' | 'checkbox'
  | 'link' | 'relation' | 'rollup' | 'formula' | 'files' | 'web' | 'email' | 'phone' | 'progress' | 'rating'
  | 'made_by' | 'made_at' | 'changed_by' | 'changed_at' | 'counter';

export interface Choice {
  id: string;
  name: string;
  tint: Tint | undefined;
  /** For a status: `todo`, `doing`, `done`, or a group of one's own. */
  group: string;
}

/** One column. */
export interface Field {
  id: string;
  name: string;
  type: FieldType;
  options: readonly Choice[];
  many: boolean;
  time: boolean;
  range: boolean;
  currency: string;
  digits: number | undefined;
  max: number;
  prefix: string;
  /** For a relation, the other table. Empty for this one. */
  to: string;
  /** Shows rows of another table that lead here. Nobody types that. */
  mirror: boolean;
  /** How a result that is a number looks. */
  show: string;
  /** What a formula gives: `number`, `text`, `yes`, `date`, `time`, `list`. */
  gives: string;
  /** Why a formula does not work. */
  error: string | undefined;
  /** The date or the person that counts. */
  main: boolean;
  note: string;
  removed: boolean;
}

export type Value = unknown;
export interface Row {
  id: string;
  values: Readonly<Record<string, Value>>;
  parent?: string;
  done?: boolean;
  archived?: boolean;
  subtasks?: { count: number; done: number };
}

export interface Group {
  value: Value;
  name: string;
  count: number;
  /** How many of the rows in `order` are in it. */
  rows?: number;
  totals?: Readonly<Record<string, Value>>;
}

/** What `look` answers. Which parts there are depends on what was asked. */
export interface Looked {
  rows?: readonly Row[];
  order?: readonly string[];
  under?: Readonly<Record<string, readonly string[]>>;
  count?: number;
  fields?: readonly { id: string; gives?: string; error?: string }[];
  groups?: readonly Group[];
  totals?: Readonly<Record<string, Value>>;
  /** What the rows are called that a relation leads to. Null for one that cannot
   * be opened. */
  titles?: Readonly<Record<string, string | null>>;
  people?: Readonly<Record<string, string>>;
}

export type ViewType = 'grid' | 'board' | 'list' | 'calendar' | 'timeline' | 'gallery' | 'form';
export interface View {
  id: string;
  name: string;
  type: ViewType;
  /** Only this person sees it. */
  mine: boolean;
  /** As it is stored, for whoever changes it. */
  fields: Readonly<Record<string, unknown>>;
}

const text = (value: unknown): string => (typeof value === 'string' ? value : '');
// Written out, so that this file needs no component. A color that is missing
// here is an error.
const TINTS: Readonly<Record<Tint, true>> = { blue: true, orange: true, teal: true, yellow: true, pink: true, green: true, purple: true, red: true };
const tintOf = (color: unknown): Tint | undefined => (typeof color === 'string' && Object.hasOwn(TINTS, color) ? (color as Tint) : undefined);

export function readChoice(one: Record<string, unknown>): Choice {
  return { id: text(one.id), name: text(one.name), tint: tintOf(one.color), group: text(one.group) };
}

export function readField({ id, fields }: NodeRecord, said?: { gives?: string; error?: string }): Field {
  const options = Array.isArray(fields.options) ? (fields.options as Record<string, unknown>[]) : [];
  const to = text(fields.to);
  return {
    id, name: text(fields.name), type: (text(fields.type) || 'text') as FieldType, options: options.map(readChoice),
    many: fields.many === true, time: fields.time === true, range: fields.range === true,
    currency: text(fields.currency), digits: typeof fields.digits === 'number' ? fields.digits : undefined,
    max: typeof fields.max === 'number' ? fields.max : 5, prefix: text(fields.prefix),
    to, mirror: fields.type === 'relation' && to !== '' && text(fields.back) !== '',
    show: text(fields.show), gives: said?.gives ?? '', error: said?.error, main: fields.main === true, note: text(fields.note), removed: fields.removed === true,
  };
}

export const readView = ({ id, kind, fields }: NodeRecord): View => ({ id, name: text(fields.name), type: (text(fields.type) || 'grid') as ViewType, mine: kind === 'my_view', fields });

/** What a relation keeps for a row: in the same table only its ID, and in
 * another one the whole ref. */
export const keptAs = (field: Field, id: string): string => (field.to === '' ? id : `${field.to}#row/${id}`);
/** And the ref of what it keeps, for a link that leads there. */
export const refOfKept = (table: string, kept: string): string => (kept.startsWith('node:') ? kept : `${table}#row/${kept}`);

const WORKED_OUT: ReadonlySet<FieldType> = new Set(['rollup', 'formula', 'made_by', 'made_at', 'changed_by', 'changed_at', 'counter']);
/** Whether people can change its cells. */
export const typed = (field: Field): boolean => !WORKED_OUT.has(field.type) && !field.mirror;
/** Whether it is a number to put on the right. */
export const numeric = (field: Field): boolean => ['number', 'money', 'percent', 'counter'].includes(field.type) || (['formula', 'rollup'].includes(field.type) && field.gives === 'number');

/** How wide a column is until somebody changes that. */
export function widthOf(field: Field): number {
  switch (field.type) {
    case 'checkbox': return 72;
    case 'number': case 'percent': case 'rating': case 'counter': case 'progress': return 110;
    case 'date': return field.range ? 190 : field.time ? 150 : 120;
    case 'status': case 'one_of': case 'money': case 'phone': return 140;
    case 'long_text': case 'relation': case 'several_of': return 220;
    default: return field.id === 'title' ? 320 : 170;
  }
}

export interface Column {
  field: Field;
  width: number;
}

/** The columns of a view, in its order. One that was added since comes last. */
export function columnsOf(view: View | undefined, fields: readonly Field[]): Column[] {
  const listed = Array.isArray(view?.fields.columns) ? (view.fields.columns as { field: string; width?: number; hidden?: boolean }[]) : [];
  const shown = fields.filter((one) => !one.removed);
  const known = new Map(shown.map((one) => [one.id, one]));
  const own = listed.flatMap(({ field, width, hidden }): Column[] => {
    const found = known.get(field);
    known.delete(field);
    return found && !hidden ? [{ field: found, width: width ?? widthOf(found) }] : [];
  });
  const rest = shown.filter((one) => known.has(one.id)).map((field) => ({ field, width: widthOf(field) }));
  // What a row is called always comes first, or nobody knows which is which.
  const all = [...own, ...rest];
  const title = all.findIndex(({ field }) => field.id === 'title');
  return title > 0 ? [all[title]!, ...all.slice(0, title), ...all.slice(title + 1)] : all;
}
