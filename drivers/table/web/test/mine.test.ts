import assert from 'node:assert/strict';
import { test } from 'node:test';
import { askMine, mineIn, sorted } from '../src/mine.ts';
import type { Field, FieldType, Row } from '../src/model.ts';
import { wordsFor } from '../../../../packages/ui/src/words.ts';

const NOW = Date.UTC(2026, 11, 24, 12);
const words = wordsFor({ now: () => NOW, timeZone: 'UTC', hour12: false });
const field = (id: string, type: FieldType, more: Partial<Field> = {}): Field => ({ id, name: id, type, options: [], main: false, many: false, ...more }) as Field;
const TASKS = [field('title', 'text'), field('state', 'status'), field('reporter', 'person'), field('fixer', 'person', { main: true }), field('found', 'date'), field('until', 'date', { main: true })];

test('each table is asked in its own words, by the columns that count', () => {
  assert.deepEqual(askMine(TASKS), { filter: { all: [{ field: 'fixer', is: 'any_of', value: ['me'] }, { field: 'done', is: 'is', value: false }] }, sort: [{ field: 'until' }], limit: 100 });
  assert.equal(askMine(TASKS.filter((one) => one.type !== 'status')), undefined, 'contacts are not to do');
  assert.equal(askMine(TASKS.filter((one) => one.type !== 'person')), undefined);
  assert.equal('sort' in askMine(TASKS.filter((one) => one.type !== 'date'))!, false);
});

test('tasks of several tables stand under when they are due', () => {
  const row = (id: string, until?: unknown): Row => ({ id, values: { title: id, ...(until !== undefined && { until }) } });
  const all = [
    ...mineIn('a', { rows: [row('later', '2027-02-01'), row('today', '2026-12-24'), row('no day')] }, TASKS, words, NOW),
    ...mineIn('b', { rows: [row('week', '2026-12-31'), row('late', '2026-12-20'), row('an hour ago', NOW - 3_600_000), row('in an hour', NOW + 3_600_000), row('later', '2027-01-01')] }, TASKS, words, NOW),
  ];
  assert.deepEqual(sorted(all).map(({ when, tasks }) => [when, ...tasks.map((one) => `${one.table}:${one.name}`)]), [
    ['late', 'b:late', 'b:an hour ago'], ['today', 'a:today', 'b:in an hour'], ['soon', 'b:week'], ['later', 'b:later', 'a:later'], ['open', 'a:no day'],
  ]);
  assert.equal(new Set(all.map((one) => one.id)).size, all.length, 'the same row in two tables is two tasks');
});
