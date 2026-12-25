import assert from 'node:assert/strict';
import { test } from 'node:test';
import { columnsFrom, type Guessed, targetOf, targetsIn, textOf, twice } from '../src/csv.ts';
import type { Field } from '../src/model.ts';

const GUESSED: Guessed[] = [
  { name: 'Task', type: 'text', field: 'title', examples: ['Paint'], filled: 3 },
  { name: 'Start', type: 'date', month_first: true, examples: ['12/24/2026'], filled: 3 },
  { name: 'Price', type: 'money', currency: 'EUR', comma: true, examples: ['1.200,50'], filled: 2 },
];

test('a file from Excel on Windows keeps its letters', () => {
  assert.equal(textOf(new TextEncoder().encode('Käse;Größe')), 'Käse;Größe');
  assert.equal(textOf(new Uint8Array([0x4b, 0xe4, 0x73, 0x65, 0x3b, 0x80])), 'Käse;€');
  assert.equal(textOf(new Uint8Array([0xff, 0xfe, 0x4b, 0, 0xe4, 0])), 'Kä');
});

test('what people choose goes to the driver, with how it is written', () => {
  assert.deepEqual(GUESSED.map(targetOf), ['field title', 'type date', 'type money']);
  assert.deepEqual(columnsFrom(GUESSED, {}), [
    { name: 'Task', field: 'title' }, { name: 'Start', type: 'date', month_first: true }, { name: 'Price', type: 'money', currency: 'EUR', comma: true },
  ]);
  assert.deepEqual(columnsFrom(GUESSED, { 0: 'type long_text', 1: 'field due', 2: 'skip' }), [
    { name: 'Task', type: 'long_text' }, { name: 'Start', field: 'due', month_first: true }, { name: 'Price', skip: true },
  ]);
});

test('two columns cannot go into one', () => {
  assert.equal(twice(columnsFrom(GUESSED, {})), undefined);
  assert.equal(twice(columnsFrom(GUESSED, { 1: 'field title' })), 'title');
});

test('a second status is not offered', () => {
  const field = (id: string, type: Field['type']) => ({ id, name: id, type }) as Field;
  const names = (fields: Field[]) => targetsIn(fields, () => true).map((one) => one.id);
  assert.ok(names([field('title', 'text')]).includes('type status'));
  assert.ok(!names([field('state', 'status')]).includes('type status'));
  assert.deepEqual(names([field('title', 'text')]).slice(0, 2), ['skip', 'field title']);
});
