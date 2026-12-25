// A table for a screen: its columns, its views, and the rows of one view.

import { type Entry, useAsk, useClient, useRecords } from '@node-black/client';
import { useEffect, useMemo, useState, useSyncExternalStore } from 'react';
import type { Table } from './change.ts';
import { type Lines, linesOf } from './lines.ts';
import { type Column, columnsOf, type Field, type Looked, readField, readView, type View } from './model.ts';
import { RowStore } from './rows.ts';

const FIELDS = { kind: 'field', sort: [{ field: 'pos' }] };
const VIEWS = { kind: 'view', sort: [{ field: 'pos' }] };
const MINE = { kind: 'my_view', sort: [{ field: 'pos' }] };
const NONE: ReadonlySet<string> = new Set();

/** What somebody looks for right now, on top of what the view says. */
export interface Narrowed {
  search?: string;
  filter?: unknown;
  sort?: readonly { field: string; down?: boolean }[];
  group?: string;
}

export interface TableNow {
  table: Table;
  fields: readonly Field[];
  views: readonly View[];
  view: View | undefined;
  columns: readonly Column[];
  /** This person may change rows. */
  may: boolean;
  /** Nothing is there yet. */
  loading: boolean;
  /** Only the beginning is there. The rest is on its way. */
  partly: boolean;
  error: string | undefined;
}

export interface RowsNow {
  store: RowStore;
  looked: Looked | undefined;
  loading: boolean;
  partly: boolean;
  error: string | undefined;
}

/** The columns and the views of a table. */
export function useTable(node: Entry, wanted: string | undefined): TableNow {
  const client = useClient();
  const { records: kept, loading, error } = useRecords(node.ref, FIELDS);
  const { records: shared, loading: finding } = useRecords(node.ref, VIEWS);
  const { records: own } = useRecords(node.ref, MINE);
  const views = useMemo(() => [...shared, ...own].map(readView), [shared, own]);
  const view = views.find((one) => one.id === wanted) ?? views[0];
  // What a formula gives, and why it does not work, only the driver can say.
  const { data } = useAsk('call', kept.some(({ fields }) => fields.type === 'formula' || fields.type === 'rollup') ? { ref: node.ref, action: 'look', input: { limit: 1 } } : null);
  const said = (data?.reply as Looked | undefined)?.fields;
  const fields = useMemo(() => kept.map((one) => readField(one, said?.find(({ id }) => id === one.id))).filter((one) => !one.removed), [kept, said]);
  const columns = useMemo(() => columnsOf(view, fields), [view, fields]);
  const table = useMemo((): Table => ({ client, ref: node.ref, status: fields.find((one) => one.type === 'status') }), [client, node.ref, fields]);
  return { table, fields, views, view, columns, may: node.level === 'write' || node.level === 'admin', loading: loading || finding, partly: false, error: error?.message };
}

/** The rows of a view: the first page at once, then the order of all of them,
 * and from then on only what comes into sight. */
export function useRows(ref: string, view: View | undefined, narrowed: Narrowed = {}): RowsNow {
  const client = useClient();
  const says = JSON.stringify({ ...(view && { view: view.id }), ...(narrowed.search && { search: narrowed.search }), ...(narrowed.filter !== undefined && { filter: narrowed.filter }), ...(narrowed.sort && { sort: narrowed.sort }), ...(narrowed.group && { group: narrowed.group }) });
  const look = useMemo(() => JSON.parse(says) as Record<string, unknown>, [says]);
  const store = useMemo(() => new RowStore(client, ref, look), [client, ref, look]);
  useEffect(() => () => store.stop(), [store]);
  const node = ref as Entry['ref'];
  const first = useAsk('call', { ref: node, action: 'look', input: { ...look, limit: 100 } });
  // The whole order waits for the first page, so that one is there sooner.
  const all = useAsk('call', first.data ? { ref: node, action: 'look', input: { ...look, order: true } } : null);
  const page = first.data?.reply as Looked | undefined;
  const whole = all.data?.reply as Looked | undefined;
  useMemo(() => { if (page) store.learn(page); }, [store, page]);
  useSyncExternalStore(store.subscribe, store.now);
  const looked = useMemo((): Looked | undefined => {
    if (whole) return whole;
    // In groups the page alone does not say where one ends.
    return page && !page.groups ? { ...page, order: (page.rows ?? []).map((one) => one.id) } : undefined;
  }, [whole, page]);
  const error = first.error ?? all.error;
  return { store, looked, loading: !looked && !error, partly: !whole && !error, error: error?.message };
}

/** The lines on the screen, and what was folded and unfolded. It is kept while
 * the app is open, so whoever comes back finds the list as it was. */
const folds = new Map<string, { open: ReadonlySet<string>; shut: ReadonlySet<string> }>();
export function useLines(key: string, looked: Looked | undefined, adds: boolean): { lines: Lines; fold: (what: 'open' | 'shut', id: string) => void } {
  const [, again] = useState(0);
  const { open, shut } = folds.get(key) ?? { open: NONE, shut: NONE };
  const lines = useMemo(() => linesOf(looked ?? {}, open, shut, adds), [looked, open, shut, adds]);
  const fold = (what: 'open' | 'shut', id: string) => {
    const next = new Set(what === 'open' ? open : shut);
    if (!next.delete(id)) next.add(id);
    folds.set(key, { open, shut, [what]: next });
    again((n) => n + 1);
  };
  return { lines, fold };
}
