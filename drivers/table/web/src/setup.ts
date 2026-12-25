// What a column can be, in the words of people: what each type is called, what
// it asks for, and what of that goes to the driver.

import type { Field as Asked, Values } from '@node-black/ui';
import type { Field, FieldType } from './model.ts';

/** In the order they are offered: what people add most comes first. */
export const TYPES: Readonly<Record<FieldType, { name: string; note: string }>> = {
  text: { name: 'Text', note: 'A line' },
  long_text: { name: 'Long text', note: 'Several lines' },
  number: { name: 'Number', note: 'To count and add up' },
  one_of: { name: 'One choice', note: 'Such as a priority' },
  several_of: { name: 'Several choices', note: 'Such as labels' },
  status: { name: 'Status', note: 'Steps, and which of them is done' },
  date: { name: 'Date', note: 'A day, a time, or from and to' },
  person: { name: 'Person', note: 'Who it is for' },
  checkbox: { name: 'Checkbox', note: 'Yes or no' },
  money: { name: 'Money', note: 'With a currency' },
  percent: { name: 'Percent', note: 'Such as 12.5%' },
  progress: { name: 'Progress', note: 'A bar from 0 to 100' },
  rating: { name: 'Rating', note: 'Stars' },
  files: { name: 'Files', note: 'Pictures and documents' },
  web: { name: 'Web address', note: '' },
  email: { name: 'Email', note: '' },
  phone: { name: 'Phone', note: '' },
  link: { name: 'Link', note: 'To anything in node.black' },
  relation: { name: 'Rows of a table', note: 'Of this one or another, both ways' },
  rollup: { name: 'Sum over rows', note: 'Counts or adds up what a relation leads to' },
  formula: { name: 'Formula', note: 'Worked out from other columns' },
  counter: { name: 'Running number', note: 'Such as T-12' },
  made_by: { name: 'Made by', note: '' },
  made_at: { name: 'Made', note: 'When it was added' },
  changed_by: { name: 'Changed by', note: '' },
  changed_at: { name: 'Changed', note: 'When it last changed' },
};

const HOWS: Readonly<Record<string, string>> = { count: 'How many', done: 'How much is done', sum: 'Sum', average: 'Average', lowest: 'Lowest', highest: 'Highest', earliest: 'Earliest', latest: 'Latest', list: 'All of them', filled: 'How many are filled', empty: 'How many are empty', unique: 'How many different' };
const LOOKS: Readonly<Record<string, string>> = { number: 'Number', money: 'Money', percent: 'Percent', progress: 'Bar' };
const names = (all: Readonly<Record<string, string>>) => Object.fromEntries(Object.entries(all).map(([id, name]) => [id, { name }]));

/** What the form asks for. `when` leaves out what a type has no use for. */
export function askColumn(fields: readonly Field[], tables: readonly { id: string; name: string }[], old?: Field): Asked[] {
  const is = (...types: FieldType[]) => (values: Values) => types.includes((old?.type ?? values.type) as FieldType);
  const relations = fields.filter((one) => one.type === 'relation');
  return [
    { id: 'name', name: 'Name', holds: 'text', required: true },
    ...(old ? [] : [{ id: 'type', name: 'Type', holds: { one_of: Object.keys(TYPES) }, required: true, options: TYPES } satisfies Asked]),
    ...(old ? [] : [{ id: 'choices', name: 'Choices', holds: 'text', long: true, help: 'One in each line. The first step of a status is where new rows begin, and the last one is done.', when: is('status', 'one_of', 'several_of') } satisfies Asked]),
    { id: 'currency', name: 'Currency', holds: 'text', example: 'EUR', when: is('money') },
    { id: 'digits', name: 'Digits after the point', holds: 'number', when: is('number', 'money', 'percent') },
    { id: 'time', name: 'With a time', holds: 'bool', when: is('date') },
    { id: 'range', name: 'With an end', holds: 'bool', when: is('date') },
    { id: 'many', name: 'Several', holds: 'bool', when: is('person', 'relation') },
    { id: 'max', name: 'Stars', holds: 'number', when: is('rating') },
    { id: 'prefix', name: 'Text before the number', holds: 'text', example: 'T-', when: is('counter') },
    ...(old ? [] : [
      { id: 'to', name: 'Table', holds: { one_of: tables.map((one) => one.id) }, options: Object.fromEntries(tables.map((one) => [one.id, { name: one.name }])), help: 'Left out, rows of this table.', when: is('relation') },
      { id: 'back_name', name: 'Called over there', holds: 'text', help: 'The other table gets a column that leads back.', when: is('relation') },
    ] satisfies Asked[]),
    { id: 'formula', name: 'Formula', holds: 'text', long: true, required: true, example: '{Price} * {Quantity}', when: is('formula') },
    { id: 'over', name: 'Over', holds: { one_of: ['subtasks', ...relations.map((one) => one.id)] }, required: true, options: { subtasks: { name: 'Subtasks' }, ...Object.fromEntries(relations.map((one) => [one.id, { name: one.name }])) }, when: is('rollup') },
    { id: 'what', name: 'Column over there', holds: 'text', help: 'Not needed to count them.', when: is('rollup') },
    { id: 'how', name: 'Shows', holds: { one_of: Object.keys(HOWS) }, required: true, options: names(HOWS), when: is('rollup') },
    { id: 'show', name: 'Looks like', holds: { one_of: Object.keys(LOOKS) }, options: names(LOOKS), when: is('formula', 'rollup') },
    { id: 'main', name: 'The one that counts', holds: 'bool', help: 'For the calendar, reminders and "my tasks".', when: is('date', 'person') },
    { id: 'note', name: 'Note', holds: 'text', help: 'Shown over its name.' },
  ];
}

/** What a form shows of a column that is there already. */
export const startColumn = (field: Field, kept: Readonly<Record<string, unknown>>): Values => ({
  name: field.name, note: field.note, currency: field.currency, digits: field.digits ?? null, time: field.time, range: field.range, many: field.many, max: field.max, prefix: field.prefix, main: field.main, show: field.show || null,
  ...Object.fromEntries(['formula', 'over', 'what', 'how'].flatMap((id) => (typeof kept[id] === 'string' ? [[id, kept[id] as string]] : []))),
});

/** The input for the driver: only what the type asks for, and nothing empty. */
export function columnInput(asked: readonly Asked[], values: Values, type: FieldType): Record<string, unknown> {
  const out: Record<string, unknown> = {};
  for (const one of asked) {
    if (one.when && !one.when({ ...values, type })) continue;
    const value = values[one.id];
    if (value === undefined || value === null || value === '' || value === false) continue;
    if (one.id === 'choices') {
      const lines = String(value).split('\n').map((line) => line.trim()).filter((line) => line !== '');
      if (lines.length > 0) out.options = choicesFrom([...new Set(lines)], type);
    } else out[one.id] = value;
  }
  return out;
}

/** For a change, what was emptied has to be said, or it stays. */
export function columnChange(asked: readonly Asked[], values: Values, before: Values, type: FieldType): Record<string, unknown> {
  const out: Record<string, unknown> = {};
  for (const one of asked) {
    if (one.when && !one.when({ ...values, type })) continue;
    const [value, was] = [values[one.id] ?? null, before[one.id] ?? null];
    if ((value === '' ? null : value) !== (was === '' ? null : was)) out[one.id] = value === '' || value === false ? null : value;
  }
  return out;
}

/** A status needs to know which steps are finished. The first is where a row
 * begins, the last is done, and everything between is on its way. */
function choicesFrom(names: readonly string[], type: FieldType): unknown[] {
  if (type !== 'status') return [...names];
  return names.map((name, i) => ({ name, group: i === names.length - 1 && names.length > 1 ? 'done' : i === 0 ? 'todo' : 'doing' }));
}
