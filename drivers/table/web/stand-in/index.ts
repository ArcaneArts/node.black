// Tables of the made-up organization, for trying the screens without a server.
// The driver itself is played by a few lines, as far as screens need. It sorts,
// groups and searches, and knows no formulas: their results are written down.

import type { Change, Manifest, NodeRecord } from '@node-black/client';
import type { PlayedDriver, Seed, World } from '@node-black/client/stand-in';
import { guessValue, withCells } from '../src/change.ts';
import { readBlock } from '../src/block.ts';
import { type Field, type Group, type Looked, readField, type Row, type Value } from '../src/model.ts';
import { readQuick } from '../src/quick.ts';
import manifest from './manifest.json' with { type: 'json' };

type Fields = Record<string, unknown>;
const DAY = 86_400_000;
const place = (n: number): string => n.toString(36).padStart(6, '0');
const dated = (at: number): string => new Date(at).toISOString().slice(0, 10);

const field = (id: string, name: string, type: string, more: Fields = {}): NodeRecord => ({ kind: 'field', id, fields: { name, type, ...more } });
const options = (...all: [name: string, color: string, group?: string][]) => all.map(([name, color, group]) => ({ id: name.toLowerCase().replaceAll(' ', '_'), name, color, ...(group && { group }) }));

const FIELDS: readonly NodeRecord[] = [
  field('title', 'Task', 'text'),
  field('status', 'Status', 'status', { options: options(['To do', '', 'todo'], ['Doing', 'blue', 'doing'], ['Waiting', 'yellow', 'doing'], ['Done', 'green', 'done']) }),
  field('owner', 'Owner', 'person', { main: true }),
  field('due', 'Due', 'date', { main: true, range: true }),
  field('priority', 'Priority', 'one_of', { options: options(['Urgent', 'red'], ['High', 'orange'], ['Normal', ''], ['Low', '']) }),
  field('tags', 'Tags', 'several_of', { options: options(['Harbor', 'teal'], ['Boats', 'purple'], ['Website', 'pink']) }),
  field('cost', 'Cost', 'money', { currency: 'EUR' }),
  field('hours', 'Hours', 'number'),
  field('ready', 'Ready', 'progress'),
  field('checked', 'Checked', 'checkbox'),
  field('worth', 'Worth it', 'rating', { max: 5 }),
  field('notes', 'Notes', 'long_text'),
  field('files', 'Files', 'files'),
  field('waits', 'Waits for', 'relation', { many: true }),
].map((one, i) => ({ ...one, fields: { ...one.fields, pos: place(i + 1) } }));

const LONG = 'Ask everybody who was there last year whether the long ropes, the short ropes and the two blue fenders came back, and if not, who might know where they are now, before we buy all of it again'.padEnd(200, '.');
type Made = [title: string, status: string, owner: string, due: number | null, more?: Fields];
const TASKS: readonly Made[] = [
  ['Book the crane for Friday', 'doing', 'dana', 1, { priority: 'urgent', tags: ['harbor'], cost: 480, hours: 2, ready: 60 }],
  ['Paint the hull of the small boat', 'doing', 'lee', 4, { due__end: 'plus 3', priority: 'high', tags: ['boats'], cost: 210.5, hours: 14, ready: 35, worth: 4 }],
  ['Write the launch page', 'waiting', 'claude', 2, { priority: 'high', tags: ['website'], hours: 5, ready: 90, notes: 'The first draft is there.\nDana reads it before anybody else.' }],
  ['Call Noor about the six people', 'to_do', 'sam', 0, { priority: 'normal' }],
  ['Order new fenders', 'to_do', 'dana', 9, { tags: ['boats', 'harbor'], cost: 96, worth: 3 }],
  [LONG, 'to_do', 'sam', null],
  ['Invite the harbor office', 'to_do', 'sam', 12, { tags: ['harbor'], priority: 'low' }],
  ['Photos from the summer', 'to_do', 'claude', 20, { tags: ['website'], hours: 3 }],
  ['Fix the lamp on the jetty', 'done', 'lee', -3, { tags: ['harbor'], cost: 34.9, hours: 1, ready: 100, checked: true, worth: 5 }],
  ['Find a caterer', 'done', 'dana', -6, { cost: 1250, hours: 4, ready: 100, checked: true }],
  ['Print the map', 'done', 'sam', -8, { cost: 60, ready: 100 }],
];

export function tasks(now: number): NodeRecord[] {
  const row = (id: string, [title, status, owner, due, more]: Made, i: number, parent?: string): NodeRecord => ({
    kind: 'row', id, fields: { title, status, owner, pos: place(i + 1), ...(due !== null && { due: dated(now + due * DAY) }), ...(status === 'done' && { done: true }), ...(parent && { parent }), ...more, ...(more?.due__end !== undefined && { due__end: dated(now + ((due ?? 0) + 3) * DAY) }) },
  });
  return [
    ...FIELDS,
    ...TASKS.map((one, i) => row(`t${i + 1}`, one, i)),
    row('t1a', ['Ask how long it takes', 'done', 'dana', -1], 0, 't1'),
    row('t1b', ['Tell the fishing boats', 'to_do', 'lee', 0], 1, 't1'),
    { kind: 'view', id: 'all', fields: { name: 'All tasks', type: 'grid', pos: place(1) } },
    { kind: 'view', id: 'by_status', fields: { name: 'By status', type: 'grid', pos: place(2), group: 'status', totals: { cost: 'sum', hours: 'sum' } } },
    { kind: 'rule', id: 'due_today', fields: { name: 'Due today', on: true, when: 'date', field: 'due', days: 0, at: '09:00', only: { field: 'done', is: 'is', value: false }, do: [{ tell: 'owner', text: 'Due {when}: {title}' }], pos: place(1) } as unknown as NodeRecord['fields'] },
    { kind: 'view', id: 'open', fields: { name: 'Open and late', type: 'grid', pos: place(4), sort: [{ field: 'due' }], filter: { all: [{ field: 'status', is: 'none_of', value: ['done'] }, { field: 'due', is: 'before', value: '2026-12-30' }] } } },
    { kind: 'view', id: 'list', fields: { name: 'List', type: 'list', pos: place(2) + 'm', group: 'status' } },
    { kind: 'view', id: 'month', fields: { name: 'Calendar', type: 'calendar', pos: place(5) } },
    { kind: 'view', id: 'time', fields: { name: 'Timeline', type: 'timeline', pos: place(6) } },
    { kind: 'view', id: 'gallery', fields: { name: 'Gallery', type: 'gallery', pos: place(7) } },
    { kind: 'view', id: 'ask', fields: { name: 'Ask for something', type: 'form', pos: place(8), intro: 'What do you need for the launch?', thanks: 'Thank you. We will have a look.', questions: [{ field: 'title', label: 'What is it?', must: true }, { field: 'priority', label: 'How soon?' }, { field: 'notes', label: 'Anything else?' }] } as unknown as NodeRecord['fields'] },
    { kind: 'view', id: 'board', fields: { name: 'Board', type: 'board', pos: place(3), group: 'status' } },
  ];
}

/** As many rows and columns as somebody wants, to see whether it stays quick. */
export function many(now: number, rows: number, columns = 60): NodeRecord[] {
  const extra = Array.from({ length: Math.max(0, columns - FIELDS.length) }, (_, i) => field(`n${i + 1}`, `Number ${i + 1}`, i % 3 === 2 ? 'money' : 'number', { pos: place(100 + i), ...(i % 3 === 2 && { currency: 'EUR' }) }));
  const all = TASKS.filter(([title]) => title !== LONG);
  return [
    ...FIELDS, ...extra,
    ...Array.from({ length: rows }, (_, i): NodeRecord => {
      const [title, status, owner, due, more] = all[(i * 7) % all.length]!;
      return { kind: 'row', id: `r${i}`, fields: { title: `${title} ${i + 1}`, status, owner, pos: place(i + 1), due: dated(now + ((due ?? 0) + (i % 90)) * DAY), ...more, ...Object.fromEntries(extra.map((one, j) => [one.id, (i * (j + 3)) % 997])) } };
    }),
    { kind: 'view', id: 'all', fields: { name: 'All', type: 'grid', pos: place(1) } },
  ];
}

/** Reads what was typed, about as the real driver does. */
function read(field: Field, value: Value, now: number, people: readonly string[]): { value: Value; end?: Value } | { why: string } {
  if (typeof value === 'object' && value !== null && 'start' in value) return { value: (value as { start: Value }).start, end: (value as { end?: Value }).end };
  // Rows of the same table are kept by their ID, and nothing else is taken.
  if (field.type === 'relation') { const all = Array.isArray(value) ? value.map(String) : value === null ? [] : [String(value)]; return all.some((one) => one.includes('#')) ? { why: `there is no row called ${all.join(', ')}` } : { value: all.length > 0 ? all : null }; }
  if (field.type === 'files') return Array.isArray(value) && value.every((one) => typeof one === 'string') ? { value: value.length > 0 ? value : null } : { why: 'must be uploaded first' };
  const guess = guessValue(field, value);
  if (guess === null || typeof guess !== 'string') return { value: guess };
  if (field.type === 'date') {
    if (/^\d{4}-\d{2}-\d{2}$/.test(guess)) return { value: guess };
    const [mark] = readQuick(guess, { now, people: [], choices: [], labels: [], dates: true, times: field.time }).marks;
    return mark?.is === 'date' ? { value: mark.day } : { why: `${guess} is not a date` };
  }
  if (['number', 'money', 'percent', 'progress', 'rating'].includes(field.type)) return { why: `${guess} is not a number` };
  if (field.type === 'status' && !field.options.some((one) => one.id === guess)) return { why: `${guess} is not one of ${field.options.map((one) => one.name).join(', ')}` };
  if (field.type === 'person') { const id = people.find((one) => one === guess.toLowerCase()); return id ? { value: id } : { why: `nobody here is called ${guess}` }; }
  return { value: guess };
}

const rowOf = ({ id, fields }: NodeRecord): Row => {
  const { pos: _, parent, done, archived, ...values } = fields as Fields;
  return { id, values, ...(typeof parent === 'string' && { parent }), ...(done === true && { done }), ...(archived === true && { archived }) };
};
const byPlace = (a: NodeRecord, b: NodeRecord): number => (String(a.fields.pos) < String(b.fields.pos) ? -1 : 1);
const text = (value: unknown): string => (typeof value === 'string' ? value : typeof value === 'number' || typeof value === 'boolean' ? String(value) : '');

/** Whether a row passes a filter. Days are compared as they are written, and of
 * the words for one it knows today. */
function passes(row: Fields, filter: unknown, now: number, me: string): boolean {
  if (filter === null || filter === undefined) return true;
  const { all, any, field: id, is, value } = filter as { all?: unknown[]; any?: unknown[]; field?: string; is?: string; value?: unknown };
  if (all) return all.every((one) => passes(row, one, now, me));
  if (any) return any.some((one) => passes(row, one, now, me));
  const own = row[id ?? ''] ?? null;
  const has = own === null ? [] : Array.isArray(own) ? own : [own];
  const wanted = (Array.isArray(value) ? value : [value]).map((one: unknown) => (one === 'me' ? me : one === 'today' ? dated(now) : one));
  const [first] = wanted as (string | number)[];
  switch (is) {
    case 'empty': return has.length === 0;
    case 'filled': return has.length > 0;
    case 'is': return value === false ? own !== true : has.includes(first);
    case 'any_of': return wanted.some((one) => has.includes(one));
    case 'none_of': case 'is_not': return !wanted.some((one) => has.includes(one));
    case 'has': return text(own).toLowerCase().includes(text(first).toLowerCase());
    case 'has_not': return !text(own).toLowerCase().includes(text(first).toLowerCase());
    case 'before': case 'below': return own !== null && first !== undefined && (own as string | number) < first;
    case 'at_most': return own !== null && first !== undefined && (own as string | number) <= first;
    case 'at_least': return own !== null && first !== undefined && ((row[`${id}__end`] ?? own) as string | number) >= first;
    case 'after': case 'above': return own !== null && first !== undefined && (own as string | number) > first;
    default: return true;
  }
}

/** What the rows are called that these ones lead to. */
const titlesOf = (some: readonly NodeRecord[], all: readonly NodeRecord[]): Record<string, string | null> => Object.fromEntries(some.flatMap((one) => (((one.fields as Fields).waits as string[] | undefined) ?? []).map((id) => [id, text(all.find((each) => each.id === id)?.fields.title)])));

function look(records: readonly NodeRecord[], input: Fields, now: number, me: string): Looked {
  const all = records.filter((one) => one.kind === 'row' && one.fields.archived !== true).toSorted(byPlace);
  if (Array.isArray(input.rows)) {
    const wanted = new Set(input.rows as string[]);
    const some = all.filter((one) => wanted.has(one.id));
    return { rows: withSubtasks(some, all), titles: titlesOf(some, all) };
  }
  const fields = records.filter((one) => one.kind === 'field').map((one) => readField(one));
  const view = records.find((one) => (one.kind === 'view' || one.kind === 'my_view') && one.id === input.view)?.fields as Fields | undefined;
  const words = text(input.search).toLowerCase();
  const ids = new Set(all.map((one) => one.id));
  let top = words ? all.filter((one) => text(one.fields.title).toLowerCase().includes(words)) : all.filter((one) => typeof one.fields.parent !== 'string' || !ids.has(one.fields.parent));
  top = top.filter((one) => passes(one.fields as Fields, view?.filter, now, me) && passes(one.fields as Fields, input.filter, now, me));
  const sort = (input.sort ?? view?.sort ?? []) as { field: string; down?: boolean }[];
  for (const { field: by, down } of sort.toReversed()) {
    const value = (one: NodeRecord): string | number | null => { const own = (one.fields as Fields)[by]; return typeof own === 'number' || typeof own === 'string' ? own : null; };
    top = top.toSorted((a, b) => {
      const [x, y] = [value(a), value(b)];
      // What has no value comes last, either way.
      if (x === null || y === null) return Number(x === null) - Number(y === null);
      return (x < y ? -1 : x > y ? 1 : 0) * (down ? -1 : 1);
    });
  }
  const group = fields.find((one) => one.id === (input.group ?? view?.group));
  let groups: Group[] | undefined;
  if (group) {
    const of = (one: NodeRecord) => (one.fields as Fields)[group.id] ?? null;
    const seen = group.options.length > 0 ? group.options.map((one) => one.id) : [...new Set(top.map(of).filter((one) => one !== null))].map(String).toSorted();
    const lanes = [...seen, null].map((value) => ({ value, rows: top.filter((one) => (value === null ? of(one) === null : of(one) === value)) })).filter((one) => one.value !== null || one.rows.length > 0);
    top = lanes.flatMap((one) => one.rows);
    const sum = (some: readonly NodeRecord[], id: string) => some.reduce((all, one) => all + (Number((one.fields as Fields)[id]) || 0), 0);
    groups = lanes.map(({ value, rows }) => ({ value, name: group.options.find((one) => one.id === value)?.name ?? String(value ?? ''), count: rows.length, rows: rows.length, totals: Object.fromEntries(Object.keys((view?.totals as object | undefined) ?? {}).map((id) => [id, sum(rows, id)])) }));
  }
  const whole = { count: top.length, fields: fields.map(({ id }) => ({ id })), ...(groups && { groups }) };
  if (input.order === true) {
    const under: Record<string, string[]> = {};
    if (!words) for (const one of all) if (typeof one.fields.parent === 'string') (under[one.fields.parent] ??= []).push(one.id);
    return { order: top.map((one) => one.id), under, ...whole };
  }
  return { rows: withSubtasks(top.slice(0, Number(input.limit ?? 100)), all), ...whole };
}
function withSubtasks(some: readonly NodeRecord[], all: readonly NodeRecord[]): Row[] {
  const below = new Map<string, { count: number; done: number }>();
  for (const { fields } of all) {
    if (typeof fields.parent !== 'string') continue;
    const now = below.get(fields.parent) ?? { count: 0, done: 0 };
    below.set(fields.parent, { count: now.count + 1, done: now.done + Number(fields.done === true) });
  }
  return some.map((one) => { const subtasks = below.get(one.id); return { ...rowOf(one), ...(subtasks && { subtasks }) }; });
}

const PEOPLE = ['sam', 'dana', 'lee', 'claude'];

const act: NonNullable<PlayedDriver['act']> = ({ action, on, input }, { records, now, me, newId }) => {
  if (action === 'look') return { reply: look(records, input, now, me) };
  const fields = records.filter((one) => one.kind === 'field').map((one) => readField(one));
  const status = fields.find((one) => one.type === 'status');
  const rows = records.filter((one) => one.kind === 'row').toSorted(byPlace);
  const known = new Map(rows.map((one) => [one.id, one]));
  const put = (id: string, { values, done }: Row, old: Fields): Change => {
    const next: Fields = { ...old, ...values, done: done === true ? true : null };
    // What a guess takes out of a row is not there any more.
    for (const key of Object.keys(old)) if (!(key in values) && !['pos', 'parent', 'archived', 'done'].includes(key)) next[key] = null;
    return { put: { kind: 'row', id, fields: Object.fromEntries(Object.entries(next).filter(([, value]) => value !== null && value !== undefined)) } };
  };
  /** Sets cells of one row, and says what did not fit. */
  const set = (id: string, own: Fields, values: Fields, refused: { row: string; field: string; why: string }[]): Change => {
    let row = rowOf({ kind: 'row', id, fields: own } as NodeRecord);
    for (const [key, value] of Object.entries(values)) {
      const field = fields.find((one) => one.id === key);
      if (!field) continue;
      const got = read(field, value, now, PEOPLE);
      if ('why' in got) { refused.push({ row: id, field: key, why: got.why }); continue; }
      row = withCells(row, [{ row: id, field, value: got.value }], status);
      if (got.end !== undefined) row = { ...row, values: { ...row.values, [`${key}__end`]: got.end } };
    }
    return put(id, row, own);
  };
  /** Places between two others. Enough for trying things, not for ever. */
  const between = (after: string | undefined, before: string | undefined, many: number): string[] => {
    const at = after === undefined ? -1 : rows.findIndex((one) => one.id === after);
    const low = at >= 0 ? text(rows[at]?.fields.pos) : before === undefined ? text(rows.at(-1)?.fields.pos) : text(rows[rows.findIndex((one) => one.id === before) - 1]?.fields.pos);
    return Array.from({ length: many }, (_, i) => `${low}m${place(i + 1)}`);
  };
  const refused: { row: string; field: string; why: string }[] = [];
  const strict = (changes: Change[], said: string, values: Fields, reply?: unknown) => {
    if (refused[0]) throw Object.assign(new Error(refused[0].why), { problem: { error: 'bad_input', field: refused[0].field, why: refused[0].why } });
    return { changes, said, values, reply };
  };
  switch (action) {
    case 'add': {
      const { id = newId(), after, before, parent, ...values } = input;
      const own: Fields = { pos: between(after as string | undefined, before as string | undefined, 1)[0], ...(parent !== undefined && { parent }), ...(status && !values.status && { status: status.options[0]?.id }) };
      return strict([set(String(id), own, values, refused)], 'added {title}', values, { id });
    }
    case 'set': {
      if (!on) throw new Error(`${action} needs the row it is about`);
      const { fields: own } = on;
      const about = Object.fromEntries(Object.entries(input).filter(([key]) => key.endsWith('__about')));
      const [change] = [set(on.id, own as Fields, Object.fromEntries(Object.entries(input).filter(([key]) => !key.includes('__'))), refused)];
      return strict('put' in change ? [{ put: { ...change.put, fields: { ...change.put.fields, ...about } as NodeRecord['fields'] } }] : [change], 'changed {title}', own as Fields);
    }
    case 'change': {
      const cells = (input.cells as { row: string; set: Fields }[] | undefined) ?? (input.rows as string[]).map((row) => ({ row, set: input.set as Fields }));
      return strict(cells.flatMap(({ row, set: values }) => { const one = known.get(row); return one ? [set(row, one.fields as Fields, values, refused)] : []; }), 'changed {count} rows', { count: cells.length }, { changed: cells.length });
    }
    case 'paste': {
      let block = readBlock(text(input.text));
      const [to, into] = [input.fields as string[], input.rows as string[]];
      if (input.fill === true && block.length === 1 && block[0]?.length === 1) block = into.map(() => to.map(() => block[0]![0]!));
      const added = between(into.at(-1), undefined, Math.max(0, block.length - into.length)).map((pos) => ({ id: newId(), pos }));
      const changes = block.map((line, i) => {
        const [id, own] = i < into.length ? [into[i]!, (known.get(into[i]!)?.fields ?? {}) as Fields] : [added[i - into.length]!.id, { pos: added[i - into.length]!.pos }];
        return set(id, own, Object.fromEntries(line.flatMap((cell, j) => (to[j] === undefined ? [] : [[to[j], cell]]))), refused);
      });
      return { changes, said: 'pasted {count} cells', values: { count: block.length * to.length }, reply: { changed: block.length * to.length - refused.length, added: added.map((one) => one.id), refused, refused_count: refused.length } };
    }
    case 'move': {
      const ids = input.rows as string[];
      const places = between(input.after as string | undefined, input.before as string | undefined, ids.length);
      return strict(ids.flatMap((id, i) => { const one = known.get(id); return one ? [set(id, { ...one.fields, pos: places[i] }, (input.set as Fields | undefined) ?? {}, refused)] : []; }), 'moved {count} rows', { count: ids.length });
    }
    case 'remove': case 'archive': {
      const ids = new Set(input.rows as string[]);
      for (const one of rows) if (ids.has(text(one.fields.parent))) ids.add(one.id);
      return { changes: [...ids].flatMap((id): Change[] => { const one = known.get(id); return !one ? [] : action === 'remove' ? [{ remove: { kind: 'row', id } }] : [{ put: { ...one, fields: { ...one.fields, archived: true } } }]; }), said: action === 'remove' ? 'removed {count} rows' : 'archived {count} rows', values: { count: ids.size } };
    }
    case 'change_field': case 'change_view': case 'change_my_view': case 'change_rule':
      if (!on) throw new Error(`${action} needs the record it is about`);
      return { changes: [{ put: { ...on, fields: Object.fromEntries(Object.entries({ ...on.fields, ...input }).filter(([, value]) => value !== null)) as NodeRecord['fields'] } }], said: 'changed {name}', values: on.fields };
    case 'read_csv': case 'import_csv': {
      const all = text(input.text);
      const [head = [], ...lines] = readBlock(all, (all.split('\n')[0] ?? '').includes(';') ? ';' : ',');
      const guessed = head.map((name, i) => {
        const cells = lines.map((line) => line[i] ?? '').filter((cell) => cell !== '');
        const found = fields.find((one) => one.name.toLowerCase() === name.toLowerCase());
        return { name, type: found?.type ?? (cells.every((cell) => /^[\d.,]+$/.test(cell)) ? 'number' : 'text'), examples: cells.slice(0, 3), filled: cells.length, ...(found && { field: found.id }) };
      });
      if (action === 'read_csv') return { reply: { columns: guessed, rows: lines.length } };
      const columns = (input.columns ?? guessed) as { name: string; type?: string; field?: string; skip?: boolean }[];
      const last = records.filter((one) => one.kind === 'field').toSorted(byPlace).at(-1);
      const made = columns.flatMap((one, i) => (one.skip || one.field ? [] : [field(`csv_${i}`, one.name, one.type ?? 'text', { pos: `${text(last?.fields.pos)}${place(i)}` })]));
      fields.push(...made.map((one) => readField(one)));
      const places = between(undefined, undefined, lines.length);
      const added = lines.map((line, j) => set(newId(), { pos: places[j], ...(status && { status: status.options[0]?.id }) }, Object.fromEntries(columns.flatMap((one, i) => (one.skip || !line[i] ? [] : [[one.field ?? `csv_${i}`, line[i]]]))), refused));
      return { changes: [...made.map((one): Change => ({ put: one })), ...added], said: 'imported {count} rows', values: { count: lines.length }, reply: { added: lines.length, refused, refused_count: refused.length } };
    }
    case 'add_view': case 'add_my_view': {
      const id = newId();
      const last = records.filter((one) => one.kind === 'view').toSorted(byPlace).at(-1);
      return { changes: [{ put: { kind: action === 'add_view' ? 'view' : 'my_view', id, fields: { ...input, pos: `${text(last?.fields.pos)}m` } as NodeRecord['fields'] } }], said: 'added the view {name}', values: input, reply: { id } };
    }
    case 'show_form': case 'fill_in': {
      const view = records.find((one) => one.kind === 'view' && one.id === input.view)?.fields as Fields | undefined;
      const asks = ((view?.questions as { field: string; label?: string; must?: boolean }[] | undefined) ?? [{ field: 'title', must: true }]).flatMap((one) => { const field = fields.find(({ id }) => id === one.field); return field ? [{ field: field.id, type: field.type, label: one.label ?? field.name, must: one.must === true, ...(field.options.length > 0 && { options: field.options }) }] : []; });
      if (action === 'show_form') return { reply: { name: view?.name, intro: view?.intro, questions: asks } };
      const id = newId();
      return strict([set(id, { pos: between(undefined, undefined, 1)[0], ...(status && { status: status.options[0]?.id }) }, (input.values ?? {}) as Fields, refused)], 'filled in {form}', { form: view?.name }, { id, thanks: view?.thanks });
    }
    case 'add_rule': {
      const id = newId();
      return { changes: [{ put: { kind: 'rule', id, fields: { on: true, ...input, pos: place(1) } as NodeRecord['fields'] } }], said: 'added the rule {name}', values: input, reply: { id } };
    }
    case 'remove_view': case 'remove_my_view': case 'remove_rule':
      if (!on) throw new Error(`${action} needs the record it is about`);
      return { changes: [{ remove: { kind: on.kind, id: on.id } }], said: 'removed {name}', values: on.fields };
    case 'add_field': {
      const { options: given = [], after, before, back_name: _, ...own } = input as Fields & { options?: (string | Fields)[] };
      const base = text(own.name).toLowerCase().replace(/[^a-z0-9]+/g, '_') || 'field';
      let id = base;
      for (let n = 2; fields.some((one) => one.id === id); n += 1) id = `${base}_${n}`;
      const all = records.filter((one) => one.kind === 'field').toSorted(byPlace);
      const at = after !== undefined ? all.findIndex((one) => one.id === after) : before !== undefined ? all.findIndex((one) => one.id === before) - 1 : all.length - 1;
      const made = given.map((one) => (typeof one === 'string' ? { name: one } : one)).map((one) => ({ id: text(one.name).toLowerCase().replaceAll(' ', '_'), ...one }));
      return { changes: [{ put: { kind: 'field', id, fields: { ...own, ...(made.length > 0 && { options: made }), pos: `${text(all[at]?.fields.pos)}m` } as NodeRecord['fields'] } }], said: 'added the field {name}', values: own, reply: { id } };
    }
    case 'change_type': {
      if (!on) throw new Error(`${action} needs the record it is about`);
      const to = { ...readField(on), type: input.type } as Field;
      const values = rows.flatMap((one) => { const value = (one.fields as Fields)[on.id]; return value === undefined ? [] : [{ row: one, value, got: read(to, typeof value === 'number' ? String(value) : value, now, PEOPLE) }]; });
      const lost = values.filter((one) => 'why' in one.got);
      const reply = { kept: values.length - lost.length, lost: lost.length, examples: lost.slice(0, 3).map((one) => ({ row: one.row.id, title: text(one.row.fields.title), was: readField(on).options.find((each) => each.id === one.value)?.name ?? String(one.value) })) };
      if (input.preview === true) return { reply };
      return { changes: [{ put: { ...on, fields: { ...on.fields, type: input.type } as NodeRecord['fields'] } }, ...values.map(({ row, value, got }): Change => ({ put: { ...row, fields: Object.fromEntries(Object.entries({ ...row.fields, [on.id]: 'why' in got ? null : got.value, ...('why' in got && { [`${on.id}__was`]: String(value) }) }).filter(([, one]) => one !== null)) as NodeRecord['fields'] } }))], said: 'made the field {name} a {type}', values: { ...on.fields, ...input }, reply };
    }
    case 'add_option': case 'change_option': case 'remove_option': {
      if (!on) throw new Error(`${action} needs the record it is about`);
      const { option, after, ...own } = input;
      const old = (on.fields.options ?? []) as Fields[];
      const one = action === 'add_option' ? { id: text(own.name).toLowerCase().replaceAll(' ', '_'), ...own } : { ...old.find((each) => each.id === option), ...own };
      const rest = old.filter((each) => each.id !== one.id);
      const to = after === undefined ? (action === 'add_option' ? rest.length : old.findIndex((each) => each.id === option)) : after === '' ? 0 : rest.findIndex((each) => each.id === after) + 1;
      return { changes: [{ put: { ...on, fields: { ...on.fields, options: action === 'remove_option' ? rest : [...rest.slice(0, to), one, ...rest.slice(to)] } as NodeRecord['fields'] } }], said: 'changed {name}', values: on.fields };
    }
    case 'remove_field':
      if (!on) throw new Error(`${action} needs the record it is about`);
      return { changes: [{ put: { ...on, fields: { ...on.fields, removed: true } } }], said: 'removed {name}', values: on.fields };
    default: return {};
  }
};

export const table: PlayedDriver = { manifest: manifest as unknown as Manifest, act };

/** Puts tables into the made-up organization. */
export function withTables(world: World, { now, rows = 0 }: { now: number; rows?: number }): World {
  const made = (id: string, name: string, parent: string, records: readonly NodeRecord[], shares?: Seed['shares']): Seed => ({ id, name, kind: 'table', parent, by: 'dana', at: now - 3 * 3_600_000, records, shares });
  return {
    ...world,
    drivers: [...world.drivers.filter((one) => one.manifest.id !== 'table'), table],
    nodes: [
      ...world.nodes,
      made('launch-tasks', 'launch tasks', 'boathouse', tasks(now), { claude: { level: 'read', only_here: false, until: null } }),
      made('empty-table', 'new table', 'boathouse', [...FIELDS.slice(0, 4), { kind: 'view', id: 'all', fields: { name: 'All', type: 'grid', pos: place(1) } }]),
      ...(rows > 0 ? [made('big-table', 'every task ever', 'boathouse', many(now, rows))] : []),
    ],
  };
}
