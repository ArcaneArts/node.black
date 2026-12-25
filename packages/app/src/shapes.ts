// Working with a node as something an app knows, such as a list of tasks,
// whatever kind it is.
//
// Which of its fields is which can differ from one node to the next. In a table,
// people make the columns, and choose which date counts. So this always asks the
// node, and never its kind.

import { type Client, type Entry, type Holds, type Kind, newId, type NodeRecord, refToRecord, useAsk } from '@node-black/client';
import { useMemo } from 'react';

type Values = Readonly<Record<string, unknown>>;

/** What a node is to an app that knows a shape. */
export interface Shaped {
  /** The type of record that fits it. */
  record: string;
  /** The shape's field on the left, the record's on the right: `{ due: 'deadline' }`. */
  fields: Readonly<Record<string, string>>;
  /** What one of the shape's fields holds here. A `due` can be a day or a moment. */
  holds: (name: string) => Holds | undefined;
  /** A record in the words of the shape: `{ title, done, due }`. */
  read: (record: NodeRecord) => Values;
  /** The other way round, for a new record or a change. What has no place here is
   * left out, and a moment becomes a day where days are kept. */
  write: (values: Values) => Record<string, unknown>;
}

const two = (n: number): string => String(n).padStart(2, '0');
/** The day it is at a moment, where this person is. */
export const dayOf = (at: number): string => {
  const day = new Date(at);
  return `${String(day.getFullYear()).padStart(4, '0')}-${two(day.getMonth() + 1)}-${two(day.getDate())}`;
};
/** The moment a day starts, where this person is. */
export const startOf = (day: string): number => {
  const [year = 0, month = 1, date = 1] = day.split('-').map(Number);
  return new Date(year, month - 1, date).getTime();
};

/** A value the way a field here keeps it. Undefined if it cannot. */
function fit(value: unknown, holds: Holds, ends: boolean): unknown {
  if (value === null) return null;
  if (typeof holds === 'object' && 'many' in holds) {
    const all = (Array.isArray(value) ? value : [value]).map((one) => fit(one, holds.many, ends)).filter((one) => one !== undefined && one !== null);
    return all.length > 0 ? all : null;
  }
  const one: unknown = Array.isArray(value) ? value[0] : value;
  if (one === undefined) return null;
  // Its driver takes a day and a moment, such as the start of an event.
  if (holds === 'any') return one;
  // Something that ends at midnight is over on the day before.
  if (holds === 'date') return typeof one === 'number' ? dayOf(ends ? one - 1 : one) : typeof one === 'string' ? one.slice(0, 10) : undefined;
  if (holds === 'time') return typeof one === 'number' ? one : typeof one === 'string' ? startOf(one) : undefined;
  if (holds === 'bool') return Boolean(one);
  if (holds === 'number') return typeof one === 'number' ? one : undefined;
  return typeof one === 'string' ? one : String(one);
}

/** Reads a shape from what a node says about itself: `describe(…).kind`. */
export function shapeOf(kind: Kind | null | undefined, shape: string): Shaped | undefined {
  const found = kind?.provides.find((one) => one.shape === shape);
  const record = kind?.records.find((one) => one.id === found?.record);
  if (!found || !record) return undefined;
  const { fields } = found;
  const holds = (name: string): Holds | undefined => record.fields.find((one) => one.id === fields[name])?.holds;
  return {
    record: record.id,
    fields,
    holds,
    read: (one) => Object.fromEntries(Object.entries(fields).flatMap(([name, own]) => (one.fields[own] === undefined ? [] : [[name, one.fields[own]]]))),
    write: (values) => Object.fromEntries(Object.entries(values).flatMap(([name, value]) => {
      const [own, held] = [fields[name], holds(name)];
      const fits = own === undefined || held === undefined || value === undefined ? undefined : fit(value, held, name === 'end');
      return own === undefined || fits === undefined ? [] : [[own, fits]];
    })),
  };
}

/** What a node is as `tasks`, `events` or `people`, on a screen. If it is nothing
 * of the kind, `as` is missing and `loading` is false. The node can be missing
 * too, for a dialog where somebody has yet to pick one. */
export function useShape(node: Pick<Entry, 'ref'> | null | undefined, shape: string): { as: Shaped | undefined; loading: boolean } {
  const { data, loading } = useAsk('describe', node ? { ref: node.ref } : null);
  return useMemo(() => ({ as: shapeOf(data?.kind, shape), loading }), [data, loading, shape]);
}

export interface Added {
  /** Where it is now, for a link. */
  ref: string;
  undo: () => void;
}

/** Puts one more in a node: a task, an event, a person. `values` are in the words
 * of the shape, and `from` leaves a comment that leads back to where it came
 * from. Undefined if the node is nothing of the kind, and an error if it is
 * refused.
 *
 * ```ts
 * const added = await addAs(client, list, 'tasks', { title, due, who: [me] }, { from: { ref: letter, name: subject, says: 'From the mail' } });
 * if (added) say(`${title} is in ${list.name}`, added.undo);
 * ``` */
export async function addAs(client: Client, node: Pick<Entry, 'ref'>, shape: 'tasks' | 'events' | 'people', values: Values, { from }: { from?: { ref: string; name: string; says?: string } | undefined } = {}): Promise<Added | undefined> {
  const { kind, entry } = await client.ask('describe', { ref: node.ref });
  const as = shapeOf(kind, shape);
  if (!as) return undefined;
  // Whatever can be done is not done yet, unless somebody says so.
  const fields = as.write(shape === 'tasks' ? { done: false, ...values } : values);
  const record: NodeRecord = { kind: as.record, id: newId(), fields };
  const it = client.do('merge', { ref: node.ref, base: entry.inside ?? 0, changes: [{ put: record }] }, { quiet: true });
  // Without a connection it waits here, and nobody has to wait for that.
  if (client.wire.online.get()) await it.done;
  const ref = refToRecord(node.ref, as.record, record.id);
  if (from) {
    // A comment, because every kind of record has those.
    const text = `${from.says ?? 'From'} [${from.name.replace(/[[\]]/g, '')}](${from.ref})`;
    client.do('comment', { ref, text }, { quiet: true }).done.catch(() => {});
  }
  return { ref, undo: it.undo };
}
