// The views of a table, in line with the page: their tabs, what can be done to
// the one in front, and what it leaves out, with a way to take that back.

import { ActMenu, type Acts, Canvas, Dialog, Find, Form, show, Tabs, useWords } from '@node-black/ui';
import { CalendarDays, ClipboardList, Columns2, Columns3, FileInput, Filter, GalleryHorizontalEnd, GanttChart, List, Pencil, Plus, SlidersHorizontal, Table2, Trash2, UserRound, X, Zap } from 'lucide-react';
import { useEffect, useRef } from 'react';
import { askFilter, asksAbout, filterFrom, formOf, type Filters, type OneFilter, readFilters, sayFilter, writeFilters } from './filters.ts';
import type { Field, View, ViewType } from './model.ts';
import './table.css';

export const VIEWS: Readonly<Record<ViewType, { name: string; note: string }>> = {
  grid: { name: 'Table', note: 'Cells, as in a spreadsheet' },
  board: { name: 'Board', note: 'Cards in lanes' },
  list: { name: 'List', note: 'One line for each' },
  calendar: { name: 'Calendar', note: 'By date' },
  timeline: { name: 'Timeline', note: 'From when to when' },
  gallery: { name: 'Gallery', note: 'With pictures' },
  form: { name: 'Form', note: 'To fill in' },
};
export const ICONS = { grid: Table2, board: Columns3, list: List, calendar: CalendarDays, timeline: GanttChart, gallery: GalleryHorizontalEnd, form: ClipboardList };

/** What a view can be changed into, and what is said about it. */
export type ChangeView = (settings: Readonly<Record<string, unknown>>, said?: string) => void;
export interface ViewDoes {
  change: ChangeView;
  add: (name: string, type: ViewType, mine: boolean) => void;
  own: () => void;
  rename: (name: string) => void;
  remove: () => void;
}
/** What belongs to the whole table and not to one view. */
export interface TableDoes { column: () => void; bring: () => void; rules: () => void }

export function askFilterOf(fields: readonly Field[], people: readonly string[], old: OneFilter | undefined, done: (one: OneFilter) => void, on?: Field): void {
  show((close) => (
    <Dialog title={old ? 'Change the filter' : 'Only rows where'} stays onClose={close}>
      <Form
        fields={askFilter(asksAbout(fields), people)} start={old ? formOf(old, asksAbout(fields)) : on ? { field: on.id } : {}} does={old ? 'Save' : 'Filter'} onCancel={close}
        onSave={(values) => {
          const one = filterFrom(values, asksAbout(fields));
          if (!one) return { '': 'Something is missing' };
          close();
          done(one);
          return undefined;
        }}
      />
    </Dialog>
  ));
}

const askView = (may: boolean, does: ViewDoes['add']) => show((close) => (
  <Dialog title="New view" stays onClose={close}>
    <Form
      fields={[
        { id: 'type', name: 'As', holds: { one_of: Object.keys(VIEWS) }, required: true, options: VIEWS },
        { id: 'name', name: 'Name', holds: 'text', example: 'Late' },
        ...(may ? [{ id: 'mine', name: 'Only for me', holds: 'bool' as const }] : []),
      ]}
      start={{ type: 'grid' }} does="Add the view" onCancel={close}
      onSave={(values) => { const type = values.type as ViewType; close(); does(String(values.name ?? '').trim() || VIEWS[type].name, type, !may || values.mine === true); }}
    />
  </Dialog>
));
const askName = (name: string, does: (name: string) => void) => show((close) => (
  <Dialog title="Rename" onClose={close}>
    <Form fields={[{ id: 'name', name: 'Name', holds: 'text', required: true }]} start={{ name }} does="Rename" onCancel={close} onSave={(values) => { close(); does(String(values.name)); }} />
  </Dialog>
));

export function ViewBar({ views, view, fields, people, person, may, does, whole, onGo, search, onSearch, found }: {
  views: readonly View[];
  view: View | undefined;
  fields: readonly Field[];
  people: readonly string[];
  person: (id: string) => string;
  may: boolean;
  does: ViewDoes;
  whole: TableDoes;
  onGo: (id: string) => void;
  search: string | null;
  onSearch: (text: string) => void;
  found: string;
}) {
  const words = useWords();
  // With many views, or on a phone, the one in front may be out of sight.
  const bar = useRef<HTMLDivElement>(null);
  useEffect(() => { bar.current?.querySelector('[role=tab][aria-selected=true]')?.scrollIntoView({ block: 'nearest', inline: 'nearest' }); }, [view?.id, views.length]);
  const day = (date: string) => { const at = words.fromDate(date); return at === null ? date : words.day(at); };
  const filters = readFilters(view?.fields.filter);
  const keep = (next: Filters, said: string) => does.change({ filter: writeFilters(next) }, said);
  const add = (old?: OneFilter, at?: number) => askFilterOf(fields, people, old, (one) => {
    const now = filters ?? { all: true, some: [] };
    keep({ ...now, some: at === undefined ? [...now.some, one] : now.some.map((each, i) => (i === at ? one : each)) }, 'Filtered');
  });
  const acts: Acts = [
    { id: 'view.filter', label: 'Filter', icon: Filter, not: () => (view === undefined ? 'Needs a view' : filters ? undefined : 'Written by hand'), does: () => add() },
    '-',
    { id: 'view.add', label: 'New view', icon: Plus, does: () => { askView(may, does.add); } },
    { id: 'view.own', label: 'Copy for me', icon: UserRound, fits: () => view !== undefined && !view.mine, does: does.own },
    { id: 'view.rename', label: 'Rename', icon: Pencil, fits: () => view !== undefined, not: () => (may || view?.mine ? undefined : 'Needs Write'), does: () => { askName(view?.name ?? '', does.rename); } },
    '-',
    { id: 'table.column', label: 'Add a column', icon: Columns2, not: () => (may ? undefined : 'Needs Write'), does: whole.column },
    { id: 'table.rules', label: 'Rules', icon: Zap, does: whole.rules },
    { id: 'table.import', label: 'Import a CSV file', icon: FileInput, not: () => (may ? undefined : 'Needs Write'), does: whole.bring },
    '-',
    { id: 'view.remove', label: 'Remove view', icon: Trash2, fits: () => views.length > 1, not: () => (may || view?.mine ? undefined : 'Needs Write'), does: does.remove },
  ];
  const sort = (Array.isArray(view?.fields.sort) ? (view.fields.sort as { field: string; down?: boolean }[]) : []).flatMap(({ field, down }) => { const one = fields.find(({ id }) => id === field); return one ? [`${one.name}${down ? ', downward' : ''}`] : []; });
  const some = filters?.some ?? [];
  return (
    <Canvas reason="Views, the search and what is left out stand in line with the page, over a grid that uses all of its width" label="View">
      <div className="tb-bar">
        <div className="tb-views" ref={bar}>
          {views.length > 0 && <Tabs label="Views" at={view?.id ?? ''} onGo={onGo} tabs={views.map((one) => ({ id: one.id, name: one.name }))} />}
          <ActMenu acts={acts} on={undefined} icon={SlidersHorizontal} about={view?.name ?? 'View'} />
        </div>
        {(some.length > 0 || sort.length > 0 || filters === undefined) && (
          <div className="tb-filters">
            {some.length > 1 && <button type="button" onClick={() => keep({ all: !(filters?.all ?? true), some }, 'Filtered')}>{filters?.all ? 'All of' : 'Any of'}</button>}
            {some.map((one, i) => (
              <span key={`${one.field}${i}`}>
                <button type="button" onClick={() => add(one, i)}>{sayFilter(one, fields, person, day)}</button>
                <button type="button" aria-label={`Remove: ${sayFilter(one, fields, person, day)}`} onClick={() => keep({ all: filters?.all ?? true, some: some.filter((_, j) => j !== i) }, 'Filtered')}><X size={12} aria-hidden /></button>
              </span>
            ))}
            {filters === undefined && <span><em>Filtered by rules written by hand</em></span>}
            {sort.length > 0 && <span><em>{`Sorted by ${sort.join(', then ')}`}</em><button type="button" aria-label="Stop sorting" onClick={() => does.change({ sort: null }, 'No longer sorted')}><X size={12} aria-hidden /></button></span>}
          </div>
        )}
        {search !== null && <Find label="Search this table" value={search} onFind={onSearch}>{found}</Find>}
      </div>
    </Canvas>
  );
}
