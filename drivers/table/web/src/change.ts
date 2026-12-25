// Changing a table. Everything shows at once, the way it will probably look,
// and the driver has the last word.

import type { Client, Doing, Guess } from '@node-black/client';
import type { Choice, Field, Looked, Row, Value } from './model.ts';
import { readBlock } from './block.ts';

/** A new value for one cell: the way it is kept, or what somebody typed. */
export interface Cell {
  row: string;
  field: Field;
  value: Value;
}

export const choiceOf = (field: Field, id: unknown): Choice | undefined => field.options.find((one) => one.id === id);

const low = (text: string): string => text.trim().toLowerCase();
const nothing = (value: Value): boolean => value === null || value === undefined || value === '' || (Array.isArray(value) && value.length === 0);

/** What a cell will look like. What only the driver can read, such as
 * "tomorrow", stays as it was typed until it answers. */
export function guessValue(field: Field, value: Value): Value {
  if (nothing(value)) return null;
  if (typeof value !== 'string') return value;
  switch (field.type) {
    case 'status': case 'one_of': return field.options.find((one) => one.id === value || low(one.name) === low(value))?.id ?? value;
    case 'several_of': {
      const names = value.split(',').map(low);
      return field.options.filter((one) => names.includes(low(one.name)) || names.includes(one.id)).map((one) => one.id);
    }
    case 'number': case 'money': case 'progress': case 'rating': case 'percent': {
      const number = Number(value.replace(/[%\s]/g, ''));
      if (Number.isNaN(number)) return value;
      return field.type === 'percent' ? number / 100 : number;
    }
    case 'checkbox': return ['yes', 'true', '1', 'x'].includes(low(value));
    case 'text': case 'web': case 'email': case 'phone': return value.trim();
    default: return value;
  }
}

/** A row with some cells changed. A status decides whether it is done, and the
 * other way round. */
export function withCells(row: Row, cells: readonly Cell[], status: Field | undefined): Row {
  const values = { ...row.values };
  let { done } = row;
  for (const { field, value } of cells) {
    const guess = guessValue(field, value);
    values[field.id] = guess;
    if (field.type === 'date' && !field.range) delete values[`${field.id}__end`];
    delete values[`${field.id}__was`];
    if (field.type === 'status') done = choiceOf(field, guess)?.group === 'done';
    if (field.id === 'done') {
      done = guess === true;
      if (status) values.status = status.options.find((one) => (one.group === 'done') === done)?.id ?? values.status;
    }
  }
  return { ...row, values, ...(done !== undefined && { done }) };
}

/** Changes every answer of `look` for this table. */
function guessLook(ref: string, change: (looked: Looked) => Looked): Guess {
  return ((op: string, input: { ref?: string; action?: string }, answer: { reply?: unknown }) => {
    if (op !== 'call' || input.ref !== ref || input.action !== 'look' || !answer.reply) return answer;
    const reply = change(answer.reply as Looked);
    return reply === answer.reply ? answer : { ...answer, reply };
  }) as unknown as Guess;
}

export interface Table {
  client: Client;
  ref: string;
  status: Field | undefined;
}
type Did = Doing<'call'>;

/** The cells of one step, by row. */
function byRow(cells: readonly Cell[]): Map<string, Cell[]> {
  const all = new Map<string, Cell[]>();
  for (const cell of cells) all.set(cell.row, [...(all.get(cell.row) ?? []), cell]);
  return all;
}

const guessCells = ({ ref, status }: Table, rows: ReadonlyMap<string, readonly Cell[]>): Guess => guessLook(ref, (looked) => {
  if (!looked.rows?.some((row) => rows.has(row.id))) return looked;
  return { ...looked, rows: looked.rows.map((row) => { const cells = rows.get(row.id); return cells ? withCells(row, cells, status) : row; }) };
});

/** Any number of cells, in one step that is undone in one step. */
export function setCells(table: Table, cells: readonly Cell[]): Did {
  const rows = byRow(cells);
  const sent = [...rows].map(([row, some]) => ({ row, set: Object.fromEntries(some.map(({ field, value }) => [field.id, nothing(value) ? null : value])) }));
  return table.client.do('call', { ref: table.ref as `node:${string}`, action: 'change', input: { cells: sent } }, { waits: true, guess: guessCells(table, rows) });
}

export interface OneFile { blob: string; name?: string; type?: string; bytes?: number }
/** The files of one cell. They have an action of their own: the core only takes
 * an uploaded file where an action says that it wants one, and "Change several"
 * takes anything, so there it would be refused. */
export function setFiles(table: Table, row: string, field: Field, files: readonly OneFile[]): Did {
  const about = Object.fromEntries(files.map(({ blob, ...facts }) => [blob, facts]));
  const ids = files.map((one) => one.blob);
  const guess = guessLook(table.ref, (looked) => (!looked.rows?.some((one) => one.id === row) ? looked : {
    ...looked, rows: looked.rows.map((one) => (one.id === row ? { ...one, values: { ...one.values, [field.id]: ids.length > 0 ? ids : null, [`${field.id}__about`]: about } } : one)),
  }));
  // Every name each time. What is not said is forgotten.
  return table.client.do('call', { ref: table.ref as `node:${string}`, action: 'set', on: row, input: { [field.id]: ids, [`${field.id}__about`]: about } }, { guess });
}

/** A block that was copied somewhere. Lines past the last row become new ones. */
export function pasteCells(table: Table, input: { text: string; fields: readonly Field[]; rows: readonly string[]; fill: boolean }): Did {
  const lines = readBlock(input.text);
  const cells = input.rows.flatMap((row, i) => input.fields.flatMap((field, j): Cell[] => {
    const text = input.fill && lines.length === 1 && lines[0]?.length === 1 ? lines[0][0] : lines[i]?.[j];
    return text === undefined ? [] : [{ row, field, value: text }];
  }));
  return table.client.do('call', {
    ref: table.ref as `node:${string}`, action: 'paste',
    input: { text: input.text, fields: input.fields.map((one) => one.id), rows: input.rows, fill: input.fill },
  }, { waits: true, guess: guessCells(table, byRow(cells)) });
}

export interface NewRow {
  id: string;
  values: Readonly<Record<string, Value>>;
  /** The number of the group it appears in. */
  group?: number | undefined;
  after?: string | undefined;
  parent?: string | undefined;
}

/** A new row, with an ID from here, so it is there at once. */
export function addRow(table: Table, { id, values, group = 0, after, parent }: NewRow): Did {
  const guess = guessLook(table.ref, (looked) => {
    if (!looked.order || looked.order.includes(id)) return looked;
    if (parent !== undefined) return { ...looked, under: { ...looked.under, [parent]: [...(looked.under?.[parent] ?? []), id] } };
    const at = after === undefined ? -1 : looked.order.indexOf(after);
    const ends = (looked.groups ?? []).slice(0, group + 1).reduce((sum, one) => sum + (one.rows ?? one.count), 0);
    const to = at >= 0 ? at + 1 : looked.groups ? ends : looked.order.length;
    return {
      ...looked,
      order: [...looked.order.slice(0, to), id, ...looked.order.slice(to)],
      ...(looked.count !== undefined && { count: looked.count + 1 }),
      ...(looked.groups && { groups: looked.groups.map((one, n) => (n === group ? { ...one, count: one.count + 1, rows: (one.rows ?? one.count) + 1 } : one)) }),
    };
  });
  return table.client.do('call', { ref: table.ref as `node:${string}`, action: 'add', input: { ...values, id, ...(after !== undefined && { after }), ...(parent !== undefined && { parent }) } }, { waits: true, guess });
}

/** Takes rows out of an order, and out of the groups they were in. */
function without(looked: Looked, gone: ReadonlySet<string>): Looked {
  if (!looked.order) return looked;
  const order: string[] = [];
  const rows = looked.groups?.map((one) => one.rows ?? one.count);
  let [group, passed] = [0, 0];
  looked.order.forEach((id, i) => {
    while (rows && looked.groups && i >= passed + (looked.groups[group]?.rows ?? looked.groups[group]?.count ?? Infinity)) {
      passed += looked.groups[group]?.rows ?? looked.groups[group]?.count ?? 0;
      group += 1;
    }
    if (!gone.has(id)) order.push(id);
    else if (rows) rows[group] = (rows[group] ?? 1) - 1;
  });
  const under = looked.under && Object.fromEntries(Object.entries(looked.under).map(([id, below]) => [id, below.filter((one) => !gone.has(one))]));
  const groups = rows && looked.groups?.map((one, n) => ({ ...one, rows: rows[n] ?? 0, count: one.count - ((one.rows ?? one.count) - (rows[n] ?? 0)) }));
  return { ...looked, order, ...(under && { under }), ...(groups && { groups }), ...(looked.count !== undefined && { count: looked.count - (looked.order.length - order.length) }) };
}

/** Removes or archives rows, with everything below them. */
export function dropRows(table: Table, ids: readonly string[], action: 'remove' | 'archive'): Did {
  const gone = new Set(ids);
  return table.client.do('call', { ref: table.ref as `node:${string}`, action, input: { rows: ids } }, { waits: true, guess: guessLook(table.ref, (looked) => without(looked, gone)) });
}

/** Moves rows to another place in the order made by hand, and perhaps changes
 * what the group they arrive in says about them. */
export function moveRows(table: Table, ids: readonly string[], to: { after?: string | undefined; before?: string | undefined; group?: number | undefined; set?: Cell | undefined }): Did {
  const moved = new Set(ids);
  const cells = byRow(to.set ? ids.map((row) => ({ ...to.set!, row })) : []);
  const place = guessLook(table.ref, (looked) => {
    if (!looked.order) return looked;
    const left = without(looked, moved);
    const near = to.after ?? to.before;
    const at = near === undefined ? -1 : left.order!.indexOf(near);
    const ends = (left.groups ?? []).slice(0, (to.group ?? 0) + 1).reduce((sum, one) => sum + (one.rows ?? 0), 0);
    const into = at >= 0 ? at + (to.after === undefined ? 0 : 1) : left.groups ? ends : left.order!.length;
    return {
      ...left,
      order: [...left.order!.slice(0, into), ...ids, ...left.order!.slice(into)],
      ...(looked.count !== undefined && { count: looked.count }),
      ...(left.groups && { groups: left.groups.map((one, n) => (n === to.group ? { ...one, count: one.count + ids.length, rows: (one.rows ?? 0) + ids.length } : one)) }),
    };
  });
  const value = guessCells(table, cells);
  const guess = ((op: never, input: never, answer: never) => (place as (...all: unknown[]) => unknown)(op, input, (value as (...all: unknown[]) => unknown)(op, input, answer))) as unknown as Guess;
  return table.client.do('call', {
    ref: table.ref as `node:${string}`, action: 'move',
    input: { rows: ids, ...(to.after !== undefined ? { after: to.after } : to.before !== undefined && { before: to.before }), ...(to.set && { set: { [to.set.field.id]: to.set.value } }) },
  }, { waits: true, guess });
}

/** Values for a block that is filled from the cells above it. Numbers and days
 * that go up by the same step go on that way. Everything else repeats. */
export function filled(from: readonly Value[], count: number): Value[] {
  const day = (value: Value) => (typeof value === 'string' && /^\d{4}-\d{2}-\d{2}$/.test(value) ? Date.parse(`${value}T00:00:00Z`) / 86_400_000 : undefined);
  const numbers = from.map((one) => (typeof one === 'number' ? one : day(one)));
  const days = from.every((one) => day(one) !== undefined);
  const step = (numbers[1] ?? 0) - (numbers[0] ?? 0);
  const even = from.length > 1 && (days || from.every((one) => typeof one === 'number')) && numbers.every((one, i) => i === 0 || Math.abs((one ?? 0) - (numbers[i - 1] ?? 0) - step) < 1e-9);
  return Array.from({ length: count }, (_, i): Value => {
    if (!even) return from[i % from.length];
    const next = Number(((numbers[numbers.length - 1] ?? 0) + step * (i + 1)).toFixed(10));
    return days ? new Date(next * 86_400_000).toISOString().slice(0, 10) : next;
  });
}
