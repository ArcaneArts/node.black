import assert from 'node:assert/strict';
import { test } from 'node:test';
import { dayIn, groupFor, knownIn, startsIn, valuesOf } from '../src/adds.ts';
import type { Field } from '../src/model.ts';
import { readQuick } from '../src/quick.ts';

const field = (id: string, type: Field['type'], more: Partial<Field> = {}): Field => ({
  id, name: id, type, options: [], many: false, time: false, range: false, currency: '', digits: undefined, max: 5, prefix: '', to: '', mirror: false, show: '', gives: '', error: undefined, main: false, note: '', removed: false, ...more,
});
const pick = (...names: string[]) => names.map((name) => ({ id: name.toLowerCase(), name, tint: undefined, group: '' }));
const FIELDS = [field('title', 'text'), field('status', 'status', { options: pick('Todo', 'High tide') }), field('made', 'date'), field('due', 'date', { main: true }), field('owner', 'person'), field('priority', 'one_of', { options: pick('High', 'Low') }), field('tags', 'several_of', { options: pick('Boat', 'Rope') })];
const PEOPLE = [{ id: 'dana', name: 'Dana' }, { id: 'lee', name: 'Lee' }];
const NOW = new Date(2026, 11, 24, 12).getTime();
const read = (text: string, fields = FIELDS) => valuesOf(readQuick(text, knownIn(fields, PEOPLE, NOW)), fields);

test('marks go into the columns that count', () => {
  assert.deepEqual(read('Paint tomorrow @dana !high #boat #rope'), { title: 'Paint', due: '2026-12-25', owner: 'dana', priority: 'high', tags: ['boat', 'rope'] });
  assert.deepEqual(read('Paint !todo'), { title: 'Paint', status: 'todo' });
});

test('several people, and a date with a time', () => {
  const fields = FIELDS.map((one) => (one.id === 'owner' ? { ...one, many: true } : one.id === 'due' ? { ...one, time: true } : one));
  assert.deepEqual(read('Call @dana @lee tomorrow 3pm', fields), { title: 'Call', owner: ['dana', 'lee'], due: new Date(2026, 11, 25, 15).getTime() });
});

test('a day in a cell is the one of whoever typed it', () => {
  // Late in the evening here it is tomorrow already somewhere else.
  const late = new Date(2026, 11, 24, 23, 30).getTime();
  const [day, moment] = [field('due', 'date'), field('due', 'date', { time: true })];
  assert.deepEqual(dayIn(day, 'tomorrow', late), { day: '2026-12-25', value: '2026-12-25' });
  assert.deepEqual(dayIn(day, ' 2026-12-28 ', late)?.value, '2026-12-28');
  assert.deepEqual(dayIn(moment, 'tomorrow 3pm', late)?.value, new Date(2026, 11, 25, 15).getTime());
  assert.deepEqual(dayIn(moment, '2026-12-28 16:30', late)?.value, new Date(2026, 11, 28, 16, 30).getTime());
  // Everything that is more than one day goes to the driver as it is.
  for (const text of ['24 dec to 2 jan', 'soonish', '', 'after tomorrow or so']) assert.equal(dayIn(day, text, late), undefined, text);
});

test('what a table has no column for stays in the name', () => {
  assert.deepEqual(read('Paint tomorrow @dana !high', [field('title', 'text')]), { title: 'Paint tomorrow @dana !high' });
});

test('a new row never begins as done', () => {
  const status = field('status', 'status', { options: [{ id: 'done', name: 'Done', tint: undefined, group: 'done' }, { id: 'todo', name: 'To do', tint: undefined, group: 'todo' }] });
  const groups = (...values: unknown[]) => values.map((value) => ({ value }));
  assert.equal(groupFor(status, groups('done', 'todo')), 1);
  assert.equal(groupFor(status, groups('todo', 'done')), 0);
  assert.equal(groupFor(status, groups(null, 'done', 'todo')), 2, 'not among those without a status either');
  assert.equal(groupFor(status, groups('done')), 0);
  assert.equal(groupFor(field('owner', 'person'), groups('dana', 'lee')), 0);
  assert.equal(groupFor(undefined, []), 0);
});

test('a row starts with what its group has in common', () => {
  assert.deepEqual(startsIn(FIELDS[1], 'todo'), { status: 'todo' });
  assert.deepEqual(startsIn(FIELDS[6], 'boat'), { tags: ['boat'] });
  assert.deepEqual(startsIn(FIELDS[1], null), {});
  assert.deepEqual(startsIn(field('x', 'formula'), 3), {});
});
