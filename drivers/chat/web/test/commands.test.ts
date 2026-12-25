import assert from 'node:assert/strict';
import { test } from 'node:test';
import type { ActionDef, Entry, FieldDef, Kind } from '@node-black/client';
import { commandIn, commandsOf, fill, matching } from '../src/commands.ts';

const field = (id: string, holds: FieldDef['holds'] = 'text', required = false): FieldDef => ({ id, name: id[0]?.toUpperCase() + id.slice(1), holds, required, indexed: false, worked_out: false });
const action = (id: string, input: FieldDef[] = [], more: Partial<ActionDef> = {}): ActionDef => ({ id, name: id, needs: 'write', on: null, below: false, can_wait: true, anyone: false, adds: null, undo: 'automatic', input, ...more });
const calendar = { id: 'calendar', actions: [action('look', [], { needs: 'read' }), action('add', [field('title', 'text', true), field('start', 'text', true), field('where')]), action('quick_add', [field('text', 'text', true)]), action('move', [], { on: 'event' }), action('receive', [field('file', 'blob', true)]), action('empty', [], { needs: 'admin' })] } as unknown as Kind;
const table = { id: 'table', actions: [action('add', [field('title', 'text', true), field('count', 'number'), field('done', 'bool')]), action('add_many', [field('rows', 'any', true)])] } as unknown as Kind;
const node = (name: string, kind: string, level: Entry['level'] = 'write') => ({ ref: `node:${name}`, name, kind, level }) as Entry;
const all = commandsOf([node('launch', 'calendar'), node('to do', 'table'), node('closed', 'table', 'read'), node('plan.md', 'file')], (id) => ({ calendar, table })[id]);

test('a command is what somebody can really use from one line', () => {
  assert.deepEqual(all.map((one) => one.words), ['launch quick_add', 'to do add', 'launch add']);
  // What one line fills comes before what wants a title and an exact time.
  assert.deepEqual(matching(all, '').map((one) => one.words), ['launch quick_add', 'to do add']);
  assert.deepEqual(matching(all, 'la').map((one) => one.words), ['launch quick_add', 'launch add']);
  assert.deepEqual(matching(all, 'add').map((one) => one.words), ['launch quick_add', 'to do add', 'launch add']);
  assert.deepEqual(matching(all, 'xyz'), []);
});

test('the name of a thing can have spaces, and one action can begin like another', () => {
  assert.equal(commandIn('/to do add Paint the small one', all)?.rest, 'Paint the small one');
  assert.equal(commandIn('/Launch QUICK_ADD lunch friday', all)?.command.words, 'launch quick_add');
  assert.equal(commandIn('/launch add', all)?.rest, '');
  assert.equal(commandIn('/launch addition', all), undefined);
  assert.equal(commandIn('/projects/launch', all), undefined);
  assert.equal(commandIn('and /launch add', all), undefined);
});

test('what was written fills the fields', () => {
  const [quick, , add] = all.map((one) => one.action.input);
  assert.deepEqual(fill(add ?? [], '"Launch call" tomorrow 15:00'), { values: { title: 'Launch call', start: 'tomorrow 15:00' }, whole: true });
  assert.deepEqual(fill(add ?? [], '“Launch call” tomorrow 15:00 where: jetty'), { values: { where: 'jetty', title: 'Launch call', start: 'tomorrow 15:00' }, whole: true });
  assert.deepEqual(fill(quick ?? [], 'lunch with Dana friday 12:30'), { values: { text: 'lunch with Dana friday 12:30' }, whole: true });
  // A clock is not the name of a field.
  assert.deepEqual(fill(add ?? [], 'title: "A: B" friday 9:00'), { values: { title: 'A: B', start: 'friday 9:00' }, whole: true });
  assert.deepEqual(fill(add ?? [], 'Launch call'), { values: { title: 'Launch call' }, whole: false });
  assert.deepEqual(fill(add ?? [], ''), { values: {}, whole: false });
});

test('what does not fit is asked for, and never guessed', () => {
  const fields = table.actions[0]?.input ?? [];
  assert.deepEqual(fill(fields, 'Paint count: 3 done: yes'), { values: { count: 3, done: true, title: 'Paint' }, whole: true });
  assert.equal(fill(fields, 'Paint count: many').whole, false);
  assert.equal(fill(fields, '"Paint" "and dry"').whole, false);
});
