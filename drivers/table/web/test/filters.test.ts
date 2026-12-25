import assert from 'node:assert/strict';
import { test } from 'node:test';
import type { Values } from '@node-black/ui';
import { askFilter, asksAbout, filterFrom, formOf, type OneFilter, readFilters, sayFilter, writeFilters } from '../src/filters.ts';
import type { Field, FieldType } from '../src/model.ts';

const field = (id: string, type: FieldType, more: Partial<Field> = {}): Field => ({
  id, name: id[0]!.toUpperCase() + id.slice(1), type, options: [], many: false, time: false, range: false, currency: '', digits: undefined, max: 5, prefix: '', to: '', mirror: false, show: '', gives: '', error: undefined, main: false, note: '', removed: false, ...more,
});
const pick = (id: string, name: string) => ({ id, name, tint: undefined, group: '' });
const FIELDS = [field('title', 'text'), field('status', 'status', { options: [pick('todo', 'To do'), pick('doing', 'Doing')] }), field('due', 'date'), field('owner', 'person'), field('cost', 'money'), field('ready', 'checkbox'), field('sum', 'formula', { gives: 'number' }), field('boats', 'relation')];
const say = (one: OneFilter) => sayFilter(one, FIELDS, (id) => ({ dana: 'Dana' })[id] ?? 'Somebody');

test('filters in words', () => {
  assert.equal(say({ field: 'due', is: 'before', value: 'today' }), 'Due is before today');
  assert.equal(sayFilter({ field: 'due', is: 'after', value: '2026-12-30' }, FIELDS, () => '', () => '30 Dec'), 'Due is after 30 Dec');
  assert.equal(say({ field: 'due', is: 'in', value: 'week+1' }), 'Due is in next week');
  assert.equal(say({ field: 'status', is: 'any_of', value: ['todo', 'doing'] }), 'Status is one of To do, Doing');
  assert.equal(say({ field: 'status', is: 'is', value: 'doing' }), 'Status is Doing', 'one that the command line wrote');
  assert.equal(say({ field: 'owner', is: 'any_of', value: ['me', 'dana'] }), 'Owner is one of me, Dana');
  assert.equal(say({ field: 'ready', is: 'is', value: false }), 'Ready is off');
  assert.equal(say({ field: 'cost', is: 'empty' }), 'Cost is empty');
  assert.equal(say({ field: 'gone', is: 'is' }), 'A column that is gone');
});

test('whether something is done has no column, and is not gone', () => {
  assert.equal(say({ field: 'done', is: 'is', value: false }), 'Not done yet');
  assert.equal(say({ field: 'done', is: 'is', value: true }), 'Done');
  const all = asksAbout(FIELDS);
  assert.equal(all.at(-1)?.id, 'done');
  assert.deepEqual(filterFrom(formOf({ field: 'done', is: 'is', value: false }, all), all), { field: 'done', is: 'is', value: false });
  assert.equal(asksAbout([FIELDS[0]!]).length, 1, 'nothing is ever done without a status');
});

test('a filter goes through the form and comes back the same', () => {
  const all: OneFilter[] = [
    { field: 'title', is: 'has', value: 'boat' }, { field: 'cost', is: 'above', value: 100 }, { field: 'due', is: 'before', value: 'today' }, { field: 'due', is: 'in', value: 'week' },
    { field: 'status', is: 'none_of', value: ['doing'] }, { field: 'owner', is: 'any_of', value: ['me', 'dana'] }, { field: 'ready', is: 'is', value: false }, { field: 'boats', is: 'filled' }, { field: 'sum', is: 'at_most', value: 0 },
  ];
  for (const one of all) assert.deepEqual(filterFrom(formOf(one, FIELDS), FIELDS), one);
  assert.equal(filterFrom({ field: 'title', 'is text': 'has', text: '' }, FIELDS), undefined, 'something is missing');
});

test('the form asks only what belongs to the column', () => {
  const seen = (values: Values) => askFilter(FIELDS, ['dana']).filter((one) => !one.when || one.when(values)).map((one) => one.id);
  assert.deepEqual(seen({}), ['field']);
  assert.deepEqual(seen({ field: 'due' }), ['field', 'is date']);
  assert.deepEqual(seen({ field: 'due', 'is date': 'in' }), ['field', 'is date', 'period']);
  assert.deepEqual(seen({ field: 'status', 'is choice': 'any_of' }), ['field', 'is choice', 'choice status']);
  // What was chosen for another column says nothing about this one.
  assert.deepEqual(seen({ field: 'title', 'is choice': 'any_of', 'is text': 'empty' }), ['field', 'is text']);
});

test('what is more than a list is left alone', () => {
  const one = { field: 'due', is: 'before', value: 'today' };
  assert.deepEqual(readFilters(null), { all: true, some: [] });
  assert.deepEqual(readFilters(one), { all: true, some: [one] });
  assert.deepEqual(readFilters({ any: [one] }), { all: false, some: [one] });
  assert.equal(readFilters({ all: [one, { any: [one] }] }), undefined);
  assert.equal(readFilters({ not: one }), undefined);
  for (const kept of [null, { all: [one] }, { any: [one, one] }]) assert.deepEqual(writeFilters(readFilters(kept)!), kept);
});
