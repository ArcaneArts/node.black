import assert from 'node:assert/strict';
import { test } from 'node:test';
import { knownIn, startsIn, valuesOf } from '../src/adds.ts';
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

test('what a table has no column for stays in the name', () => {
  assert.deepEqual(read('Paint tomorrow @dana !high', [field('title', 'text')]), { title: 'Paint tomorrow @dana !high' });
});

test('a row starts with what its group has in common', () => {
  assert.deepEqual(startsIn(FIELDS[1], 'todo'), { status: 'todo' });
  assert.deepEqual(startsIn(FIELDS[6], 'boat'), { tags: ['boat'] });
  assert.deepEqual(startsIn(FIELDS[1], null), {});
  assert.deepEqual(startsIn(field('x', 'formula'), 3), {});
});
