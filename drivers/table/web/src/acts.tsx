// What can be done to columns, rows and views. Each change of a view is kept for
// everybody who uses it.

import { type Client, nodeOf, refOf as toRef } from '@node-black/client';
import { type Acts, count, Dialog, Form, say, show } from '@node-black/ui';
import { Archive, ArrowDownAZ, ArrowUpAZ, EyeOff, Group, Pencil, Trash2, X } from 'lucide-react';
import type { Column, Field, View } from './model.ts';

const refOf = (ref: string) => toRef(nodeOf(ref));

/** Changes how a view looks. Without a view there is nothing to keep it in. */
export function changeView(client: Client, ref: string, view: View | undefined, change: Record<string, unknown>) {
  if (!view) return undefined;
  const kind = view.mine ? 'my_view' : 'view';
  return client.do('call', { ref: refOf(ref), action: `change_${kind}`, on: view.id, input: change }, { waits: true });
}

/** The columns as a view keeps them. */
export const keptColumns = (columns: readonly Column[], view: View | undefined): { field: string; width: number; hidden?: boolean }[] => {
  const hidden = (Array.isArray(view?.fields.columns) ? (view.fields.columns as { field: string; width?: number; hidden?: boolean }[]) : []).filter((one) => one.hidden);
  return [...columns.map(({ field, width }) => ({ field: field.id, width })), ...hidden.map((one) => ({ field: one.field, width: one.width ?? 170, hidden: true }))];
};

export interface OnColumn {
  client: Client;
  ref: string;
  field: Field;
  view: View | undefined;
  columns: readonly Column[];
  may: boolean;
}
const needs = ({ may, view }: OnColumn): string | undefined => (!may && !view?.mine ? 'Needs Write' : view ? undefined : 'Needs a view');
const groups: readonly Field['type'][] = ['status', 'one_of', 'several_of', 'person', 'checkbox', 'date', 'relation', 'rating', 'text', 'made_by', 'changed_by'];

const sort = (down: boolean) => ({ client, ref, field, view }: OnColumn) => { changeView(client, ref, view, { sort: [{ field: field.id, down }] }); };
export const columnActs: Acts<OnColumn> = [
  { id: 'column.up', label: 'Sort upward', icon: ArrowDownAZ, not: needs, does: sort(false) },
  { id: 'column.down', label: 'Sort downward', icon: ArrowUpAZ, not: needs, does: sort(true) },
  { id: 'column.unsort', label: 'Stop sorting', icon: X, fits: ({ view }) => Array.isArray(view?.fields.sort) && view.fields.sort.length > 0, not: needs, does: ({ client, ref, view }) => { changeView(client, ref, view, { sort: null }); } },
  { id: 'column.group', label: 'Group by this', icon: Group, fits: ({ field, view }) => groups.includes(field.type) && view?.fields.group !== field.id, not: needs, does: ({ client, ref, field, view }) => { changeView(client, ref, view, { group: field.id }); } },
  { id: 'column.ungroup', label: 'Stop grouping', icon: X, fits: ({ field, view }) => view?.fields.group === field.id, not: needs, does: ({ client, ref, view }) => { changeView(client, ref, view, { group: null }); } },
  '-',
  { id: 'column.rename', label: 'Rename', icon: Pencil, not: ({ may }) => (may ? undefined : 'Needs Write'), does: ({ client, ref, field }) => { askName(field.name, (name) => { client.do('call', { ref: refOf(ref), action: 'change_field', on: field.id, input: { name } }); }); } },
  {
    id: 'column.hide', label: 'Hide', icon: EyeOff, fits: ({ field }) => field.id !== 'title', not: needs,
    does: ({ client, ref, field, view, columns }) => {
      const it = changeView(client, ref, view, { columns: keptColumns(columns, view).map((one) => (one.field === field.id ? { ...one, hidden: true } : one)) });
      say(`${field.name} is hidden in this view`, it?.undo);
    },
  },
  '-',
  { id: 'column.remove', label: 'Remove', icon: Trash2, fits: ({ field }) => field.id !== 'title', not: ({ may }) => (may ? undefined : 'Needs Write'), does: ({ client, ref, field }) => { say(`${field.name} is removed`, client.do('call', { ref: refOf(ref), action: 'remove_field', on: field.id }).undo); } },
];

/** Asks for one name. Columns are drawn anew while somebody types elsewhere, so
 * it is not typed into the head of the column itself. */
function askName(name: string, does: (name: string) => void): void {
  show((close) => (
    <Dialog title="Rename" onClose={close}>
      <Form fields={[{ id: 'name', name: 'Name', holds: 'text', required: true }]} start={{ name }} does="Rename" onCancel={close} onSave={(values) => { does(String(values.name)); close(); }} />
    </Dialog>
  ));
}

export interface OnRows {
  ids: readonly string[];
  may: boolean;
  drop: (ids: readonly string[], action: 'remove' | 'archive') => void;
}
const write = ({ may }: OnRows): string | undefined => (may ? undefined : 'Needs Write');
export const rowActs: Acts<OnRows> = [
  { id: 'row.archive', label: 'Archive', icon: Archive, not: write, does: ({ ids, drop }) => drop(ids, 'archive') },
  { id: 'row.remove', label: ({ ids }) => (ids.length > 1 ? `Remove ${count(ids.length, 'row')}` : 'Remove'), icon: Trash2, keys: 'Mod+Backspace', not: write, does: ({ ids, drop }) => drop(ids, 'remove') },
];
