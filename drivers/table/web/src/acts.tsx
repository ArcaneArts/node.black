// What can be done to columns, rows and views. Each change of a view is kept for
// everybody who uses it.

import { type Client, nodeOf, refOf as toRef } from '@node-black/client';
import { type Acts, count, say } from '@node-black/ui';
import { Archive, ArrowDownAZ, ArrowUpAZ, EyeOff, Filter, Group, ListChecks, Pencil, Plus, Shapes, Trash2, X } from 'lucide-react';
import { addColumn, changeType, editChoices, editColumn } from './column-dialogs.tsx';
import type { Column, Field, View } from './model.ts';
import type { ChangeView } from './view-bar.tsx';

const refOf = (ref: string) => toRef(nodeOf(ref));

/** The columns as a view keeps them. */
export const keptColumns = (columns: readonly Column[], view: View | undefined): { field: string; width: number; hidden?: boolean }[] => {
  const hidden = (Array.isArray(view?.fields.columns) ? (view.fields.columns as { field: string; width?: number; hidden?: boolean }[]) : []).filter((one) => one.hidden);
  return [...columns.map(({ field, width }) => ({ field: field.id, width })), ...hidden.map((one) => ({ field: one.field, width: one.width ?? 170, hidden: true }))];
};

export interface OnColumn {
  client: Client;
  ref: string;
  field: Field;
  fields: readonly Field[];
  view: View | undefined;
  columns: readonly Column[];
  may: boolean;
  change: ChangeView;
  /** Asks for a filter on this column. */
  onFilter: (field: Field) => void;
}
const needs = ({ view }: OnColumn): string | undefined => (view ? undefined : 'Needs a view');
const writes = ({ may }: OnColumn): string | undefined => (may ? undefined : 'Needs Write');
/** Types whose cells nobody types, or that need more than another type. */
const FIXED: readonly Field['type'][] = ['status', 'relation', 'rollup', 'formula', 'counter', 'made_by', 'made_at', 'changed_by', 'changed_at'];
const groups: readonly Field['type'][] = ['status', 'one_of', 'several_of', 'person', 'checkbox', 'date', 'relation', 'rating', 'text', 'made_by', 'changed_by'];

const sort = (down: boolean) => ({ field, change }: OnColumn) => change({ sort: [{ field: field.id, down }] }, `Sorted by ${field.name}`);
export const columnActs: Acts<OnColumn> = [
  { id: 'column.up', label: 'Sort upward', icon: ArrowDownAZ, not: needs, does: sort(false) },
  { id: 'column.down', label: 'Sort downward', icon: ArrowUpAZ, not: needs, does: sort(true) },
  { id: 'column.unsort', label: 'Stop sorting', icon: X, fits: ({ view }) => Array.isArray(view?.fields.sort) && view.fields.sort.length > 0, not: needs, does: ({ change }) => change({ sort: null }, 'No longer sorted') },
  { id: 'column.filter', label: 'Filter', icon: Filter, not: needs, does: ({ field, onFilter }) => onFilter(field) },
  { id: 'column.group', label: 'Group by this', icon: Group, fits: ({ field, view }) => groups.includes(field.type) && view?.fields.group !== field.id, not: needs, does: ({ field, change }) => change({ group: field.id }, `Grouped by ${field.name}`) },
  { id: 'column.ungroup', label: 'Stop grouping', icon: X, fits: ({ field, view }) => view?.fields.group === field.id, not: needs, does: ({ change }) => change({ group: null }, 'No longer grouped') },
  '-',
  { id: 'column.edit', label: 'Edit', icon: Pencil, not: writes, does: ({ client, ref, fields, field }) => editColumn({ client, ref, fields }, field) },
  { id: 'column.choices', label: 'Choices', icon: ListChecks, fits: ({ field }) => ['status', 'one_of', 'several_of'].includes(field.type), not: writes, does: ({ client, ref, field }) => editChoices({ client, ref }, field) },
  { id: 'column.type', label: 'Another type', icon: Shapes, fits: ({ field }) => field.id !== 'title' && !FIXED.includes(field.type), not: writes, does: ({ client, ref, fields, field }) => changeType({ client, ref, fields }, field) },
  { id: 'column.after', label: 'Add beside it', icon: Plus, not: writes, does: ({ client, ref, fields, field }) => addColumn({ client, ref, fields }, { after: field.id }) },
  {
    id: 'column.hide', label: 'Hide', icon: EyeOff, fits: ({ field }) => field.id !== 'title', not: needs,
    does: ({ field, view, columns, change }) => change({ columns: keptColumns(columns, view).map((one) => (one.field === field.id ? { ...one, hidden: true } : one)) }, `${field.name} is hidden`),
  },
  '-',
  { id: 'column.remove', label: 'Remove', icon: Trash2, fits: ({ field }) => field.id !== 'title', not: writes, does: ({ client, ref, field }) => { say(`${field.name} is removed`, client.do('call', { ref: refOf(ref), action: 'remove_field', on: field.id }).undo); } },
];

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
