import assert from 'node:assert/strict';
import { test } from 'node:test';
import type { Values } from '@node-black/ui';
import type { Field, FieldType } from '../src/model.ts';
import { askColumn, columnChange, columnInput, startColumn, TYPES } from '../src/setup.ts';
import manifest from '../stand-in/manifest.json' with { type: 'json' };

const field = (id: string, type: FieldType, more: Partial<Field> = {}): Field => ({
  id, name: id, type, options: [], many: false, time: false, range: false, currency: '', digits: undefined, max: 5, prefix: '', to: '', mirror: false, show: '', gives: '', error: undefined, main: false, note: '', removed: false, ...more,
});
const FIELDS = [field('title', 'text'), field('boats', 'relation')];
const seen = (values: Values) => askColumn(FIELDS, []).filter((one) => !one.when || one.when(values)).map((one) => one.id);
const input = (values: Values) => columnInput(askColumn(FIELDS, []), values, values.type as FieldType);
const action = (id: string) => manifest.kinds[0]!.actions.find((one) => one.id === id)!.input;

test('the driver knows every type and every setting that is asked for', () => {
  const types = (action('add_field').find((one) => one.id === 'type')!.holds as { one_of: string[] }).one_of;
  assert.deepEqual(Object.keys(TYPES).toSorted(), types.toSorted());
  const known = new Set(action('add_field').map((one) => one.id));
  // Choices are typed as lines and sent as options.
  assert.deepEqual(askColumn(FIELDS, []).map((one) => one.id).filter((id) => !known.has(id)), ['choices']);
  const changes = new Set(action('change_field').map((one) => one.id));
  assert.deepEqual(askColumn(FIELDS, [], FIELDS[0]).map((one) => one.id).filter((id) => !changes.has(id)), []);
  const hows = (action('add_field').find((one) => one.id === 'how')!.holds as { one_of: string[] }).one_of;
  assert.deepEqual((askColumn(FIELDS, []).find((one) => one.id === 'how')!.holds as { one_of: string[] }).one_of.toSorted(), hows.toSorted());
});

test('a type asks only for what it needs', () => {
  assert.deepEqual(seen({ type: 'text' }), ['name', 'type', 'note']);
  assert.deepEqual(seen({ type: 'money' }), ['name', 'type', 'currency', 'digits', 'note']);
  assert.deepEqual(seen({ type: 'rollup' }), ['name', 'type', 'over', 'what', 'how', 'show', 'note']);
});

test('what was filled in for another type does not go along', () => {
  assert.deepEqual(input({ name: 'Price', type: 'money', currency: 'EUR', digits: 0, formula: '{a}', note: '' }), { name: 'Price', type: 'money', currency: 'EUR', digits: 0 });
});

test('the steps of a status begin and end somewhere', () => {
  assert.deepEqual(input({ name: 'State', type: 'status', choices: 'New\n  Doing\n\nTested\nDone\nDone' }).options, [{ name: 'New', group: 'todo' }, { name: 'Doing', group: 'doing' }, { name: 'Tested', group: 'doing' }, { name: 'Done', group: 'done' }]);
  assert.deepEqual(input({ name: 'Size', type: 'one_of', choices: 'S\nM' }).options, ['S', 'M']);
});

test('a change says only what changed, and what was emptied', () => {
  const old = field('cost', 'money', { name: 'Cost', currency: 'EUR', digits: 2, note: 'With tax' });
  const [asked, before] = [askColumn(FIELDS, [], old), startColumn(old, {})];
  assert.deepEqual(columnChange(asked, before, before, 'money'), {});
  assert.deepEqual(columnChange(asked, { ...before, name: 'Price', digits: null, note: '' }, before, 'money'), { name: 'Price', digits: null, note: null });
});
