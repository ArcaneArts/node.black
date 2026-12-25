import assert from 'node:assert/strict';
import { test } from 'node:test';
import type { Client, Guess } from '@node-black/client';
import { addRow, dropRows, filled, moveRows, pasteCells, setCells, setFiles, type Table } from '../src/change.ts';
import type { Field, Looked } from '../src/model.ts';

const field = (id: string, type: Field['type'], options: [id: string, group?: string][] = []): Field => ({
  id, name: id, type, options: options.map(([one, group = '']) => ({ id: one, name: one.replace('_', ' '), tint: undefined, group })),
  many: false, time: false, range: false, currency: '', digits: undefined, max: 5, prefix: '', to: '', mirror: false, show: '', gives: '', error: undefined, main: false, note: '', removed: false,
});
const STATUS = field('status', 'status', [['to_do', 'todo'], ['done', 'done']]);
const [TITLE, SIZE, DUE] = [field('title', 'text'), field('size', 'number'), field('due', 'date')];

/** Keeps what was sent, and the guess that came with it. */
function open() {
  const sent: { action: string; input: Record<string, unknown> }[] = [];
  let guess: Guess | undefined;
  const client = { do: (_: string, input: { action: string; input: Record<string, unknown> }, more: { guess: Guess }) => { sent.push(input); guess = more.guess; return {}; } } as unknown as Client;
  const table: Table = { client, ref: 'node:t', status: STATUS };
  const after = (looked: Looked, ref = 'node:t'): Looked => ((guess as unknown as (...all: unknown[]) => { reply: Looked })('call', { ref, action: 'look' }, { reply: looked })).reply;
  return { table, sent, after };
}
const ROWS: Looked = { rows: [{ id: 'a', values: { title: 'A', status: 'to_do', due: '2026-12-24', due__was: 'soon' }, done: false }, { id: 'b', values: { title: 'B' } }] };

test('cells change at once, and a status decides what is done', () => {
  const { table, sent, after } = open();
  setCells(table, [{ row: 'a', field: STATUS, value: 'done' }, { row: 'a', field: SIZE, value: ' 12 ' }, { row: 'a', field: DUE, value: 'tomorrow' }]);
  assert.deepEqual(sent[0], { ref: 'node:t', action: 'change', input: { cells: [{ row: 'a', set: { status: 'done', size: ' 12 ', due: 'tomorrow' } }] } });
  const { rows } = after(ROWS);
  assert.deepEqual(rows?.[0], { id: 'a', values: { title: 'A', status: 'done', due: 'tomorrow', size: 12 }, done: true });
  assert.equal(rows?.[1], ROWS.rows?.[1], 'a row that did not change is the same object, so it is not drawn again');
  assert.equal(after(ROWS, 'node:other'), ROWS);
});

test('files go one by one, with all of their names', () => {
  const { table, sent, after } = open();
  setFiles(table, 'a', field('files', 'files'), [{ blob: 'b1', name: 'plan.pdf', bytes: 9 }, { blob: 'b2' }]);
  assert.deepEqual(sent[0], { ref: 'node:t', action: 'set', on: 'a', input: { files: ['b1', 'b2'], files__about: { b1: { name: 'plan.pdf', bytes: 9 }, b2: {} } } });
  assert.deepEqual(after(ROWS).rows?.[0]?.values.files, ['b1', 'b2']);
  assert.equal(after(ROWS).rows?.[1], ROWS.rows?.[1]);
});

test('nothing clears a cell', () => {
  const { table, sent, after } = open();
  setCells(table, [{ row: 'a', field: TITLE, value: '' }]);
  assert.deepEqual(sent[0]?.input, { cells: [{ row: 'a', set: { title: null } }] });
  assert.equal(after(ROWS).rows?.[0]?.values.title, null);
});

test('a pasted block goes into the cells it covers, and one cell fills all', () => {
  const { table, after } = open();
  pasteCells(table, { text: 'X\t3\r\nY\t4\r\nZ\t5\r\n', fields: [TITLE, SIZE], rows: ['a', 'b'], fill: false });
  assert.deepEqual(after(ROWS).rows?.map(({ values }) => [values.title, values.size]), [['X', 3], ['Y', 4]]);
  pasteCells(table, { text: '7', fields: [SIZE], rows: ['a', 'b'], fill: true });
  assert.deepEqual(after(ROWS).rows?.map(({ values }) => values.size), [7, 7]);
});

const group = (name: string, rows: number) => ({ value: name, name, count: rows, rows });
const ORDER: Looked = { order: ['a', 'b', 'c', 'd'], under: { a: ['a1', 'x'] }, count: 6, groups: [group('To do', 2), group('Doing', 0), group('Done', 2)] };
const seen = ({ order, groups }: Looked) => `${order?.join('')} ${groups?.map((one) => one.rows).join('')}`;

test('a new row is there before the server knows', () => {
  const { table, sent, after } = open();
  addRow(table, { id: 'new', values: { title: 'N' }, group: 1 });
  assert.equal(seen(after(ORDER)), 'abnewcd 212');
  assert.equal(after(ORDER).count, 7);
  addRow(table, { id: 'n', values: {}, after: 'a' });
  assert.equal(seen(after(ORDER)), 'anbcd 302');
  assert.deepEqual(sent[1]?.input, { id: 'n', after: 'a' });
  addRow(table, { id: 'n', values: {}, parent: 'b' });
  assert.deepEqual(after(ORDER).under, { a: ['a1', 'x'], b: ['n'] });
  assert.equal(seen(after({ ...ORDER, order: ['n'] })), 'n 202', 'the server has it already');
});

test('rows go, and their groups get smaller', () => {
  const { table, after } = open();
  dropRows(table, ['b', 'c', 'x'], 'remove');
  const left = after(ORDER);
  assert.equal(seen(left), 'ad 101');
  assert.deepEqual([left.under, left.count], [{ a: ['a1'] }, 4]);
});

test('rows move to another place and another group', () => {
  const { table, sent, after } = open();
  moveRows(table, ['d'], { before: 'b', group: 0, set: { row: '', field: STATUS, value: 'to_do' } });
  assert.equal(seen(after(ORDER)), 'adbc 301');
  assert.deepEqual(sent[0]?.input, { rows: ['d'], before: 'b', set: { status: 'to_do' } });
  moveRows(table, ['a', 'b'], { group: 1 });
  assert.equal(seen(after(ORDER)), 'abcd 022');
  moveRows(table, ['a'], { after: 'c', group: 2 });
  assert.equal(seen(after(ORDER)), 'bcad 103');
  assert.equal(after(ORDER).count, 6);
});

test('filling down repeats, or goes on with the same step', () => {
  assert.deepEqual(filled(['x'], 3), ['x', 'x', 'x']);
  assert.deepEqual(filled([1], 2), [1, 1]);
  assert.deepEqual(filled([1, 3], 3), [5, 7, 9]);
  assert.deepEqual(filled([0.1, 0.2], 2), [0.3, 0.4]);
  assert.deepEqual(filled([1, 2, 5], 4), [1, 2, 5, 1]);
  assert.deepEqual(filled(['2026-12-30', '2026-12-31'], 2), ['2027-01-01', '2027-01-02']);
  assert.deepEqual(filled(['a', 1], 3), ['a', 1, 'a']);
});
