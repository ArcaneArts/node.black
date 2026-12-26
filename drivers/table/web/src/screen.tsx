// The page of a table: its views, and the rows of the one that is chosen.

import { go, KeepHere, type KindScreen, Lately, NodeComments, NodeScreen, replace, useRoute, useTalks, WhoHas, withQuery } from '@node-black/app';
import { type Entry, newId, useClient } from '@node-black/client';
import { Act, type Action, Dialog, Loading, Nothing, openMenu, say, show, Strip, useWidth, useWords } from '@node-black/ui';
import { MessageSquare, PanelRight, Plus, Search } from 'lucide-react';
import { useCallback, useMemo, useRef, useState } from 'react';
import { columnActs, keptColumns, rowActs } from './acts.tsx';
import { groupFor, startsIn } from './adds.ts';
import { addColumn } from './column-dialogs.tsx';
import { addRow, dropRows, setCells } from './change.ts';
import { BoardView } from './board-view.tsx';
import { CalendarView, TimelineView } from './dates-view.tsx';
import { FormView } from './form-view.tsx';
import { GalleryView } from './gallery-view.tsx';
import { Grid } from './grid.tsx';
import type { Field, Value } from './model.ts';
import { QuickAdd, type QuickHandle } from './quick-add.tsx';
import { ListView } from './list-view.tsx';
import { RowView } from './row-view.tsx';
import { openRules } from './rules-dialog.tsx';
import type { Names } from './say.ts';
import { Steps } from './undo.ts';
import { useLines, useRows, useTable } from './use-table.ts';
import { usePeople } from './people.ts';
import { readFilters, writeFilters } from './filters.ts';
import { importCsv } from './import-dialog.tsx';
import { useView } from './use-view.ts';
import { askFilterOf, ViewBar } from './view-bar.tsx';

const HEIGHTS = { short: 34, medium: 52, tall: 80 } as const;

/** A table, or one row of it by itself, for a link that leads there. */
/** How an app for only this shows it: by its name, with the way back to all. */
export interface InApp { title?: string; back?: { to: string; name: string } }
export default function TableScreen({ node, at, title, back }: KindScreen & InApp) {
  const own = { ...(title !== undefined && { title }), ...(back && { back }) };
  return at.kind === 'record' && at.type === 'row' ? <RowPage key={at.id} node={node} at={at} id={at.id} own={own} /> : <TablePage node={node} own={own} />;
}

function RowPage({ node, at, id, own }: KindScreen & { id: string; own: InApp }) {
  const { table, fields, may, loading } = useTable(node, undefined);
  const people = usePeople(node);
  const words = useWords();
  const names = useMemo((): Names => ({ person: people.nameOf, title: () => undefined, words }), [people, words]);
  const steps = useRef(new Steps()).current;
  const add = (values: Record<string, Value>, { parent }: { parent: string }) => { steps.do(() => addRow(table, { id: newId(), values, parent })); };
  return (
    <NodeScreen {...own} node={node} at={at} room="reading" panel={null}>
      {loading ? <Loading as="page" /> : <RowView node={node} id={id} table={table} fields={fields} names={names} people={people} steps={steps} may={may} onAdd={add} />}
    </NodeScreen>
  );
}

function TablePage({ node, own }: { node: Entry; own: InApp }) {
  const client = useClient();
  const { query } = useRoute();
  const wanted = new URLSearchParams(query).get('view') ?? undefined;
  const opened = new URLSearchParams(query).get('row');
  const { table, fields, views, view, columns, may, loading, error } = useTable(node, wanted);
  const [search, setSearch] = useState<string | null>(null);
  const { store, looked, loading: waits, error: failed } = useRows(node.ref, loading ? undefined : view, { ...(search && { search }), ...(view?.type === 'board' && !view.fields.group && table.status && { group: table.status.id }) });
  const { lines, fold } = useLines(`${node.ref} ${view?.id ?? ''}`, looked, may && !search);
  const words = useWords();
  const people = usePeople(node);
  const names = useMemo((): Names => ({ person: people.nameOf, title: (ref) => store.titles.get(ref), words }), [people, store, words, looked]);
  const steps = useRef(new Steps()).current;
  const quick = useRef<QuickHandle>(null);
  const phone = useWidth() === 'phone';
  const board = view?.type === 'board';
  const grouped = fields.find((one) => one.id === view?.fields.group) ?? (board ? table.status : undefined);

  const add = useCallback((values: Record<string, Value>, where: { group?: number; after?: string; parent?: string } = {}) => {
    const id = newId();
    const starts = where.group === undefined ? {} : startsIn(grouped, looked?.groups?.[where.group]?.value);
    const all = { ...starts, ...values };
    store.learn({ rows: [{ id, values: all }] });
    steps.do(() => addRow(table, { id, values: all, ...where }));
    return id;
  }, [table, store, steps, grouped, looked]);
  const drop = useCallback((ids: readonly string[], action: 'remove' | 'archive') => {
    if (ids.length === 0) return;
    const it = steps.do(() => dropRows(table, ids, action));
    say(`${ids.length === 1 ? String(store.row(ids[0]!)?.values.title ?? 'The row') : `${ids.length.toLocaleString('en')} rows`} ${ids.length === 1 ? 'is' : 'are'} ${action === 'remove' ? 'removed' : 'archived'}`, it.undo);
  }, [table, store, steps]);
  const { does, forAll, quietly } = useView(client, node.ref, view, may);
  const onFilter = useCallback((field: Field) => {
    const now = readFilters(view?.fields.filter);
    if (!now) return void say('This view has filters that were written by hand. They are changed there.');
    askFilterOf(fields, people.ids, undefined, (one) => does.change({ filter: writeFilters({ ...now, some: [...now.some, one] }) }, 'Filtered'), field);
  }, [view, fields, people, does]);
  const onColumn = useCallback((field: Field, at: { x: number; y: number }) => openMenu({ at, about: field.name, acts: columnActs, on: { client, ref: node.ref, field, fields, view, columns, may, change: does.change, onFilter } }), [client, node.ref, fields, view, columns, may, does, onFilter]);
  const onRows = useCallback((ids: readonly string[], at: { x: number; y: number }) => openMenu({ at, about: ids.length === 1 ? String(store.row(ids[0]!)?.values.title ?? 'Row') : `${ids.length} rows`, acts: rowActs, on: { ids, may, drop } }), [store, may, drop]);

  const whole = { column: () => addColumn({ client, ref: node.ref, fields }), bring: () => importCsv({ client, ref: node.ref, fields }), rules: () => openRules({ node: node.ref, fields, views, people: people.all, may }) };
  const into = groupFor(grouped, lines.groups);
  const toAdd: Action<Entry> = { id: 'table.quick', label: 'Add', icon: Plus, keys: 'Mod+Enter', does: () => {
    // Only a grid has a field for it in sight.
    if (quick.current) return quick.current.focus();
    show((close) => (
      <Dialog title="New" onClose={close}>
        <QuickAdd starts fields={fields} people={people.all} now={people.now} onAdd={(values) => add(values, lines.groups.length > 0 ? { group: into } : {})} onLeave={close} />
      </Dialog>
    ));
  } };
  // The browser only finds what is drawn, and that is forty rows of them all.
  const toSearch: Action<Entry> = { id: 'table.search', label: 'Search', icon: Search, keys: 'Mod+F', does: () => setSearch(search === null ? '' : null) };
  const talks = useTalks(node.ref);
  const open = (id: string | null) => (id === null ? replace : go)(withQuery(query, { row: id }));
  const beside = opened === null ? {
    // A grid needs the width. The comments wait behind their button.
    name: 'Comments', icon: MessageSquare, count: talks.length, closed: true, children: <><NodeComments node={node} /><Lately node={node} most={4} /><KeepHere node={node} /><WhoHas node={node} /></>,
  } : {
    // On a phone this stands over the row. Its own name is right below, where it
    // can be changed, so this says where the row belongs.
    name: node.name, icon: PanelRight, open: true, onOpen: (to: boolean) => { if (!to) open(null); },
    children: <RowView key={opened} node={node} id={opened} table={table} fields={fields} names={names} people={people} steps={steps} may={may} onAdd={add} />,
  };
  const adds = (group: number) => <QuickAdd ref={group === into ? quick : undefined} fields={fields} people={people.all} now={people.now} onAdd={(values) => add(values, lines.groups.length > 0 ? { group } : {})} />;
  const tick = (id: string, done: boolean) => {
    const to = table.status?.options.find((one) => (one.group === 'done') === done);
    if (table.status && to) steps.do(() => setCells(table, [{ row: id, field: table.status!, value: to.id }]));
  };
  const dates = { label: node.name, table, fields, columns, view, search: search ?? '', steps, people: people.all, now: people.now, may, phone, onOpen: open, onAdd: add };
  const problem = error ?? failed;
  const total = looked?.count ?? 0;
  return (
    <NodeScreen
      {...own} node={node} room={board || view?.type === 'gallery' ? 'normal' : view?.type === 'form' ? 'reading' : 'full'}
      panel={beside}
      acts={may ? [toAdd, toSearch] : [toSearch]}
      main={may ? <Act main do={toAdd} on={node} /> : undefined}
      tools={<Act quiet do={toSearch} on={node} />}
      strip={problem ? <Strip tone="trouble" title="This view does not work.">{problem}</Strip> : forAll ? <Strip tone="quiet" title={`${forAll.said}, for everybody.`} act={{ label: 'Only for me', does: forAll.onlyMe }} /> : undefined}
    >
      {!loading && (
        <ViewBar
          views={views} view={view} fields={fields} people={people.ids} person={people.nameOf} may={may} does={does} whole={whole} onGo={(id) => replace(withQuery(query, { view: id }))}
          search={search} onSearch={setSearch} found={looked ? `${total.toLocaleString('en')} found` : ''}
        />
      )}
      {loading || (waits && !['calendar', 'timeline', 'form'].includes(view?.type ?? '')) ? <Loading /> : total === 0 && search ? <Nothing title="Nothing found" /> : board && looked ? (
        <BoardView
          key={view.id} label={node.name} table={table} fields={fields} columns={columns} view={view} grouped={grouped} looked={looked} store={store} names={names} steps={steps}
          people={people.all} now={people.now} may={may} onOpen={open} onAdd={add} drop={drop}
        />
      ) : view?.type === 'calendar' ? <CalendarView key={view.id} {...dates} /> : view?.type === 'timeline' ? <TimelineView key={view.id} {...dates} /> : view?.type === 'form' ? (
        <FormView key={view.id} node={node.ref} view={view} fields={fields} people={people.ids} may={may} change={does.change} />
      ) : view?.type === 'gallery' && looked ? (
        <GalleryView key={view.id} label={node.name} node={node.ref} fields={fields} columns={columns} view={view} looked={looked} store={store} names={names} now={people.now} onOpen={open} />
      ) : view?.type === 'list' ? (
        <ListView
          key={view.id} label={node.name} lines={lines} store={store} columns={columns} grouped={grouped} names={names} now={people.now} may={may} ticks={table.status !== undefined} phone={phone}
          onTick={tick} onOpen={open} onFold={fold} onRows={onRows} adds={adds}
        />
      ) : (
        <Grid
          key={view?.id ?? ''} label={node.name} table={table} columns={columns} frozen={phone ? 1 : Number(view?.fields.frozen ?? 1)} height={HEIGHTS[(view?.fields.height as keyof typeof HEIGHTS | undefined) ?? 'short']}
          lines={lines} store={store} names={names} steps={steps} people={people.ids} now={people.now} may={may} grouped={grouped}
          onOpen={open} onFold={fold} onColumn={onColumn} onRows={onRows} onRemove={(ids) => drop(ids, 'remove')}
          onWidth={(field, width) => quietly({ columns: keptColumns(columns, view).map((one) => (one.field === field ? { ...one, width } : one)) })}
          onOrder={(field, before) => {
            const all = keptColumns(columns, view);
            const [moved, rest] = [all.filter((one) => one.field === field), all.filter((one) => one.field !== field)];
            const at = before === undefined ? rest.length : rest.findIndex((one) => one.field === before);
            quietly({ columns: [...rest.slice(0, at), ...moved, ...rest.slice(at)] });
          }}
          onInsert={(after) => add({}, after === undefined ? {} : { after })}
          adds={adds}
        >
          {may && <Act quiet do={{ label: 'Add a column', icon: Plus, does: whole.column }} />}
        </Grid>
      )}
    </NodeScreen>
  );
}
