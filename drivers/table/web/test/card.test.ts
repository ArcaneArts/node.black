import assert from 'node:assert/strict';
import { test } from 'node:test';
import { cardOf, smallOf } from '../src/card.ts';
import type { Field, Row } from '../src/model.ts';
import { wordsFor } from '../../../../packages/ui/src/words.ts';

const NOW = Date.UTC(2026, 11, 24, 12);
const words = wordsFor({ now: () => NOW, timeZone: 'UTC', hour12: false });
const field = (id: string, type: Field['type'], more: Partial<Field> = {}): Field => ({
  id, name: id, type, options: [], many: false, time: false, range: false, currency: '', digits: undefined, max: 5, prefix: '', to: '', mirror: false, show: '', gives: '', error: undefined, main: false, note: '', removed: false, ...more,
});
const pick = (id: string, name: string, tint?: 'blue') => ({ id, name, tint, group: '' });
const COLUMNS = [field('title', 'text'), field('status', 'status', { options: [pick('doing', 'Doing', 'blue')] }), field('due', 'date'), field('owner', 'person'), field('priority', 'one_of', { options: [pick('high', 'High', 'blue')] }), field('tags', 'several_of', { options: [pick('boat', 'Boat')] })].map((one) => ({ field: one, width: 100 }));
const row = (values: Row['values'], more: Partial<Row> = {}): Row => ({ id: 'r', values: { title: 'Paint', ...values }, ...more });
const small = (one: Row, columns = COLUMNS) => smallOf(one, columns, words, NOW, 'status');

test('a card says when, who and what for, and not what its lane says', () => {
  const card = cardOf(small(row({ status: 'doing', due: '2026-12-25', owner: 'dana', priority: 'high', tags: ['boat'] }, { subtasks: { count: 3, done: 1 } })));
  assert.deepEqual(card, { id: 'r', name: 'Paint', note: 'Tomorrow, 1 of 3', who: ['dana'], tags: [{ name: 'High', tint: 'blue' }, { name: 'Boat' }] });
});

test('late is what should be done by now, and today is not late', () => {
  const late = (values: Row['values'], more: Partial<Row> = {}) => small(row(values, more)).late;
  assert.equal(late({ due: '2026-12-23' }), true);
  assert.equal(late({ due: '2026-12-24' }), false);
  assert.equal(late({ due: '2026-12-23' }, { done: true }), false);
  assert.equal(late({ due: NOW - 60_000 }), true);
  assert.equal(late({ due: NOW + 60_000 }), false);
  assert.equal(late({ due: '2026-12-20', due__end: '2026-12-28' }), false, 'a range is late after its end');
  assert.deepEqual(cardOf(small(row({ due: '2026-12-23' }))).live, { tone: 'attention', text: 'Yesterday' });
});

test('an empty row and hidden columns', () => {
  assert.deepEqual(cardOf(small({ id: 'x', values: {} })), { id: 'x', name: 'No name', who: [], tags: [] });
  const card = cardOf(small(row({ due: '2026-12-25', owner: 'dana' }), COLUMNS.filter((one) => one.field.id !== 'due')));
  assert.deepEqual([card.note, card.who], [undefined, ['dana']]);
});
