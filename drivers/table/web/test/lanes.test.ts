import assert from 'node:assert/strict';
import { test } from 'node:test';
import { lanesOf, placeIn, valueIn, whyNot } from '../src/lanes.ts';
import type { Field, Looked } from '../src/model.ts';

const field = (type: Field['type'], more: Partial<Field> = {}): Field => ({
  id: 'x', name: 'Status', type, options: [{ id: 'todo', name: 'To do', tint: undefined, group: 'todo' }, { id: 'done', name: 'Done', tint: 'green', group: 'done' }],
  many: false, time: false, range: false, currency: '', digits: undefined, max: 5, prefix: '', to: '', mirror: false, show: '', gives: '', error: undefined, main: false, note: '', removed: false, ...more,
});
const LOOKED: Looked = { order: ['a', 'b', 'c', 'd', 'e'], groups: [{ value: 'todo', name: 'To do', count: 3, rows: 3 }, { value: 'done', name: 'Done', count: 1, rows: 1 }, { value: null, name: '', count: 1, rows: 1 }] };

test('each lane has its rows, and says how many there are', () => {
  const lanes = lanesOf(LOOKED, field('status'), (_, name) => name, 2);
  assert.deepEqual(lanes.map((one) => [one.name, one.ids.join(''), one.count, one.tint]), [['To do', 'ab', 3, undefined], ['Done', 'd', 1, 'green'], ['No status', 'e', 1, undefined]]);
});

test('a move changes one value, and keeps the others where there are several', () => {
  assert.equal(valueIn(field('status'), 'todo', 'todo', 'done'), 'done');
  assert.equal(valueIn(field('status'), 'todo', 'todo', null), null);
  assert.deepEqual(valueIn(field('several_of'), ['a', 'b'], 'a', 'c'), ['b', 'c']);
  assert.deepEqual(valueIn(field('several_of'), ['a', 'b'], 'a', 'b'), ['b'], 'it has that one already');
  assert.equal(valueIn(field('person', { many: true }), ['dana'], 'dana', null), null);
});

test('its place counts only in the order made by hand', () => {
  const [lane, , empty] = lanesOf({ ...LOOKED, order: ['a', 'b', 'c', 'd'] }, field('status'), (_, name) => name, 9);
  assert.deepEqual(placeIn(lane!, 'b', false, 'x'), { before: 'b' });
  assert.deepEqual(placeIn(lane!, null, false, 'c'), { after: 'b' });
  assert.deepEqual(placeIn(empty!, null, false, 'x'), {});
  assert.deepEqual(placeIn(lane!, 'b', true, 'x'), {});
});

test('what is worked out cannot be changed by moving', () => {
  assert.equal(whyNot(field('status')), undefined);
  assert.equal(whyNot(field('formula')), 'Status is worked out');
});
