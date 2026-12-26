// One row with everything in it: its name, its fields, its subtasks and what
// people say about it. Every change is kept at once, like in the grid.

import { go, NodeComments, TextPart, toRef, useSaid } from '@node-black/app';
import { type Entry, nodeOf, refOf, refToRecord, useAsk, useList, useNode, useRecords } from '@node-black/client';
import { Act, ActRow, Canvas, Checklist, count, Dialog, Feed, Find, List, Loading, Nothing, PickOne, PickPerson, PickTime, say as tell, Section, show, size, SomeOf, Switch, useWords } from '@node-black/ui';
import { Paperclip, Plus, X } from 'lucide-react';
import { useMemo, useRef, useState } from 'react';
import { CellView } from './cell.tsx';
import { type OneFile, setCells, setFiles, type Table } from './change.ts';
import { type Field, keptAs, type Looked, readField, refOfKept, type Row, typed, type Value } from './model.ts';
import type { People } from './people.ts';
import { QuickAdd } from './quick-add.tsx';
import { listOf, type Names, say, sayToEdit } from './say.ts';
import type { Steps } from './undo.ts';
import './table.css';

interface About {
  table: Table;
  row: Row;
  names: Names;
  people: People;
  steps: Steps;
  may: boolean;
}

/** One row, asked for by itself, so it can be opened from anywhere. */
export function useRow(ref: string, id: string | null): { row: Row | undefined; titles: Looked['titles']; loading: boolean } {
  const { data, loading } = useAsk('call', id === null ? null : { ref: ref as Entry['ref'], action: 'look', input: { rows: [id] } });
  const looked = data?.reply as Looked | undefined;
  return { row: looked?.rows?.[0], titles: looked?.titles, loading };
}

export function RowView({ node, id, table, fields, names: known, people, steps, may, onAdd }: Omit<About, 'row'> & {
  node: Entry;
  id: string;
  fields: readonly Field[];
  onAdd: (values: Record<string, Value>, where: { parent: string }) => void;
}) {
  const { row, titles, loading } = useRow(node.ref, id);
  const { records: below } = useRecords(node.ref, { kind: 'row', only: [{ field: 'parent', is: 'equal', value: id }], sort: [{ field: 'pos' }] });
  const itself = refToRecord(node.ref, 'row', id);
  // It can be long, so it does not come with every row of a view.
  const { data: whole } = useAsk('get_record', { ref: itself });
  const names = useMemo((): Names => ({ ...known, title: (ref) => titles?.[ref] ?? known.title(ref) }), [known, titles]);
  if (!row) return loading ? <Loading as="page" /> : <Nothing title="This row is gone">Somebody removed it. Undo brings it back.</Nothing>;
  const about: About = { table, row, names, people, steps, may };
  const title = fields.find((one) => one.id === 'title');
  const text = String(whole?.record.fields.text ?? '');
  const subtasks = below.filter((one) => one.fields.archived !== true).map((one) => ({ id: one.id, name: String(one.fields.title ?? '') || 'No name', done: one.fields.done === true }));
  const tick = (one: { id: string }, done: boolean) => {
    const status = table.status;
    const to = status?.options.find((each) => (each.group === 'done') === done);
    if (status && to) steps.do(() => setCells(table, [{ row: one.id, field: status, value: to.id }]));
  };
  return (
    <>
      <Canvas reason="The name and the fields of a row, changed where they stand" label={String(row.values.title ?? 'Row')}>
        <div className="tb-one">
          {title && <LineField key={`${id} title`} field={title} about={about} large />}
          {fields.filter((one) => one.id !== 'title' && !(empty(row.values[one.id]) && fixed(one))).map((field) => (
            // A switch says its own name.
            <div key={`${id} ${field.id}`} className="tb-fact" data-whole={field.type === 'checkbox' || undefined}>
              {field.type !== 'checkbox' && <span title={field.note || undefined}>{field.name}</span>}
              <div><Editor field={field} about={about} /></div>
            </div>
          ))}
        </div>
      </Canvas>
      {whole && (text !== '' || may) && (
        <Section title="Text">
          <TextPart id={itself} node={node} text={text} label="Write something" can={may} onSave={(next) => { steps.do(() => setCells(table, [{ row: id, field: TEXT, value: next === '' ? null : next }])); }} />
        </Section>
      )}
      {(subtasks.length > 0 || may) && (
        <Section title="Subtasks">
          {subtasks.length > 0 && <Checklist label="Subtasks" items={subtasks} {...(may && table.status && { onTick: tick })} />}
          {may && <QuickAdd label="Add a subtask" fields={fields} people={people.all} now={people.now} onAdd={(values) => onAdd(values, { parent: id })} />}
        </Section>
      )}
      <Section title="Comments"><NodeComments node={node} about={itself} /></Section>
      <Past of={itself} />
    </>
  );
}

/** Everything that happened to this row, the newest first. */
function Past({ of }: { of: Entry['ref'] }) {
  const said = useSaid();
  const { items, more, bringMore, error } = useList('history', { ref: of, limit: 20 });
  const happened = useMemo(() => items.map((one, i) => ({ id: `${one.change ?? 'made'} ${i}`, who: one.who.user?.id ?? '', did: one.said.map(said).join(', '), at: one.at })), [items]);
  if (error || happened.length === 0) return null;
  return (
    <Section title="History" quiet>
      <Feed happened={happened} />
      {more && <ActRow><Act do={{ label: 'What was before', does: bringMore }} /></ActRow>}
    </Section>
  );
}

/** What a row says at length. Every row has it, and it is no column. */
const TEXT = readField({ kind: 'field', id: 'text', fields: { name: 'Text', type: 'long_text' } });

const empty = (value: Value): boolean => value === null || value === undefined || value === '' || (Array.isArray(value) && value.length === 0);
/** What cannot be changed here. While it is empty too, it only takes up room. */
const fixed = (field: Field): boolean => !typed(field) || field.type === 'link';

function Editor({ field, about }: { field: Field; about: About }) {
  const { table, row, names, people, steps, may } = about;
  const words = useWords();
  const value = row.values[field.id];
  const keep = (next: Value) => { steps.do(() => setCells(table, [{ row: row.id, field, value: next }])); };
  if (field.type === 'link') return <LinksField refs={listOf(row.values[field.id])} />;
  if (field.type === 'files') return <FilesField field={field} about={about} />;
  if (field.type === 'relation' && typed(field)) return <RowsField field={field} about={about} />;
  if (fixed(field)) return <CellView field={field} row={row} names={names} />;
  const not = may ? {} : { not: 'Needs Write' };
  switch (field.type) {
    case 'status': case 'one_of':
      return <PickOne label={field.name} options={field.options.map(({ id, name, tint }) => ({ id, name, ...(tint && { tint }) }))} value={typeof value === 'string' ? value : null} onPick={keep} clears={field.type === 'one_of'} none={`No ${field.name.toLowerCase()}`} {...not} />;
    case 'several_of':
      return may ? <SomeOf label={field.name} options={field.options.map(({ id, name, tint }) => ({ id, name, ...(tint && { tint }) }))} value={listOf(value)} onPick={keep} /> : <CellView field={field} row={row} names={names} />;
    case 'person':
      return <PickPerson label={field.name} people={people.ids} value={listOf(value)} several={field.many} onPick={(ids) => keep(field.many ? ids : (ids[0] ?? null))} {...not} />;
    case 'checkbox':
      return <Switch name={field.name} on={value === true} onSwitch={keep} {...not} />;
    case 'date': {
      const at = (one: Value) => (typeof one === 'number' ? one : typeof one === 'string' ? words.fromDate(one) : null);
      const back = (one: number | null): Value => (one === null ? null : field.time ? one : words.date(one));
      const [start, end] = [at(value), at(row.values[`${field.id}__end`])];
      return (
        <>
          <PickTime label={field.name} value={start} clock={field.time} clears onPick={(one) => keep(one !== null && end !== null && end >= one ? { start: back(one), end: back(end) } : back(one))} {...not} />
          {field.range && start !== null && <PickTime label={`${field.name}, end`} value={end} clock={field.time} clears min={start} onPick={(one) => keep(one === null ? back(start) : { start: back(start), end: back(one) })} {...not} />}
        </>
      );
    }
    default: return <LineField field={field} about={about} />;
  }
}

// inside a canvas: what this row leads to in the tree
function LinksField({ refs }: { refs: readonly string[] }) {
  return <div className="tb-files">{refs.map((ref) => <span key={ref}><LinkOut to={ref} /></span>)}</div>;
}
// inside a canvas: one of those, to go there
function LinkOut({ to }: { to: string }) {
  const { data, error } = useNode(refOf(nodeOf(to)));
  // A row of a table is called something itself.
  const { data: row } = useAsk('get_record', to.includes('#row/') ? { ref: to as Entry['ref'] } : null);
  const address = toRef(to as Entry['ref']);
  if (error) return <em>No access</em>;
  const name = String(row?.record.fields.title ?? '') || data?.name;
  return <a data-ours="" href={address} onClick={(e) => { if (e.metaKey || e.ctrlKey || e.shiftKey) return; e.preventDefault(); go(address); }}>{name ?? ' '}</a>;
}

// inside a canvas: rows of a table that this one leads to
function RowsField({ field, about: { table, row, names, steps, may } }: { field: Field; about: About }) {
  const now = listOf(row.values[field.id]);
  const set = (refs: readonly string[]) => { steps.do(() => setCells(table, [{ row: row.id, field, value: refs.length > 0 ? refs : null }])); };
  const to = (kept: string) => toRef(refOfKept(table.ref, kept) as Entry['ref']);
  const add = () => show((close) => (
    <Dialog title={field.name} onClose={close}>
      <FindRow table={field.to || table.ref} field={field} without={field.to === '' ? [...now, row.id] : now} onPick={(kept) => { close(); set(field.many ? [...now, kept] : [kept]); }} />
    </Dialog>
  ));
  return (
    <div className="tb-files">
      {now.map((ref) => {
        const title = names.title(ref);
        return (
          <span key={ref} data-shut={title === null || undefined}>
            {title === null ? <em>No access</em> : <a data-ours="" href={to(ref)} onClick={(e) => { if (e.metaKey || e.ctrlKey || e.shiftKey) return; e.preventDefault(); go(to(ref)); }}>{title ?? ' '}</a>}
            {may && <button type="button" aria-label={`Take out ${title ?? 'the row'}`} onClick={() => set(now.filter((one) => one !== ref))}><X size={13} aria-hidden /></button>}
          </span>
        );
      })}
      {may && <button type="button" onClick={add}><Plus size={13} aria-hidden />{field.many || now.length === 0 ? 'Add' : 'Another one'}</button>}
    </div>
  );
}

/** Finds a row of a table by its name. */
function FindRow({ table, field, without, onPick }: { table: string; field: Field; without: readonly string[]; onPick: (ref: string) => void }) {
  const [text, setText] = useState('');
  const { data, loading } = useAsk('call', { ref: table as Entry['ref'], action: 'look', input: { fields: ['title'], limit: 30, ...(text.trim() && { search: text.trim() }) } });
  const rows = ((data?.reply as Looked | undefined)?.rows ?? []).map((one) => ({ id: keptAs(field, one.id), name: String(one.values.title ?? '') || 'No name' })).filter((one) => !without.includes(one.id));
  return (
    <>
      <Find label="Find a row" value={text} onFind={setText} onEnter={() => { if (!loading && rows[0]) onPick(rows[0].id); }} />
      {rows.length > 0 ? <List label="Rows" few={30} rows={rows} onOpen={({ id }) => onPick(id)} /> : loading ? <Loading /> : <Nothing title="Nothing found" />}
    </>
  );
}

// inside a canvas: files in a row, to open, to add and to take out
function FilesField({ field, about: { table, row, steps, may } }: { field: Field; about: About }) {
  const [going, setGoing] = useState(0);
  const input = useRef<HTMLInputElement>(null);
  const known = (row.values[`${field.id}__about`] ?? {}) as Record<string, Omit<OneFile, 'blob'>>;
  const now = listOf(row.values[field.id]).map((blob) => ({ blob, ...known[blob] }));
  const set = (files: readonly OneFile[]) => { steps.do(() => setFiles(table, row.id, field, files)); };
  const add = async (files: readonly File[]) => {
    setGoing(files.length);
    try {
      const made = await Promise.all(files.map(async (file) => ({ blob: (await table.client.wire.run('upload', {}, { bytes: file })).id, name: file.name, type: file.type, bytes: file.size })));
      set([...now, ...made]);
    } catch (e) {
      tell(`${files.length === 1 ? files[0]!.name : `${files.length} files`} could not be added: ${e instanceof Error ? e.message : String(e)}`);
    } finally {
      setGoing(0);
    }
  };
  return (
    <div className="tb-files" onDragOver={(e) => { if (may && e.dataTransfer.types.includes('Files')) e.preventDefault(); }} onDrop={(e) => { if (!may || e.dataTransfer.files.length === 0) return; e.preventDefault(); e.stopPropagation(); void add([...e.dataTransfer.files]); }}>
      {now.map((one) => (
        <span key={one.blob}>
          <a href={table.client.wire.address({ ref: refToRecord(table.ref, 'row', row.id), blob: one.blob })} target="_blank" rel="noreferrer">{one.name ?? 'File'}</a>
          {one.bytes !== undefined && <small>{size(one.bytes)}</small>}
          {may && <button type="button" aria-label={`Take out ${one.name ?? 'the file'}`} onClick={() => set(now.filter((each) => each.blob !== one.blob))}><X size={13} aria-hidden /></button>}
        </span>
      ))}
      {may && (
        <button type="button" disabled={going > 0} onClick={() => input.current?.click()}><Paperclip size={13} aria-hidden />{going > 0 ? `Adding ${count(going, 'file')}` : 'Add files'}</button>
      )}
      <input ref={input} type="file" multiple hidden aria-label={`Add to ${field.name}`} onChange={(e) => { const files = [...(e.target.files ?? [])]; e.target.value = ''; if (files.length > 0) void add(files); }} />
    </div>
  );
}

// inside a canvas: a text or a number that is changed where it stands
function LineField({ field, about: { table, row, names, steps, may }, large = false }: { field: Field; about: About; large?: boolean }) {
  const [text, setText] = useState<string | null>(null);
  const now = sayToEdit(field, row, names);
  const many = field.type === 'long_text' || large;
  const keep = () => {
    if (text !== null && text !== now) steps.do(() => setCells(table, [{ row: row.id, field, value: text }]));
    setText(null);
  };
  return (
    <textarea
      className="tb-line" data-large={large || undefined} rows={1} aria-label={field.name} readOnly={!may} placeholder={large ? 'No name' : 'Empty'}
      value={text ?? (field.type === 'long_text' || large ? now : say(field, row, names))}
      onFocus={() => { if (may) setText(now); }}
      onChange={(e) => setText(e.target.value)} onBlur={keep}
      onKeyDown={(e) => {
        if (e.nativeEvent.isComposing) return;
        if (e.key === 'Enter' && !(many && !large) && !e.shiftKey) { e.preventDefault(); e.currentTarget.blur(); }
        if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); setText(null); requestAnimationFrame(() => (e.target as HTMLElement).blur()); }
      }}
    />
  );
}
