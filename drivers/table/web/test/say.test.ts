import assert from 'node:assert/strict';
import { test } from 'node:test';
import type { Words } from '@node-black/ui';
import type { Field, Row } from '../src/model.ts';
import { readBlock, sayBlock } from '../src/block.ts';
import { type Names, say, sayPlain, sayToEdit } from '../src/say.ts';
import { wordsFor } from '../../../../packages/ui/src/words.ts';

const words: Words = wordsFor({ now: () => Date.UTC(2026, 11, 24, 9), timeZone: 'Europe/Berlin', hour12: false });
const names: Names = { person: (id) => ({ dana: 'Dana', lee: 'Lee' })[id] ?? 'Somebody', title: (ref) => ({ 'node:a#row/1': 'Harbor', 'node:b': null })[ref], words };
const field = (type: Field['type'], more: Partial<Field> = {}): Field => ({
  id: 'x', name: 'X', type, options: [{ id: 'doing', name: 'In progress', tint: 'blue', group: 'doing' }, { id: 'boat', name: 'Boat', tint: undefined, group: '' }],
  many: false, time: false, range: false, currency: '', digits: undefined, max: 5, prefix: '', to: '', mirror: false, show: '', gives: '', error: undefined, main: false, note: '', removed: false, ...more,
});
const row = (x: unknown, more: Record<string, unknown> = {}): Row => ({ id: '1', values: { x, ...more } });

test('every type of cell in words', () => {
  const says: [Field, Row, string][] = [
    [field('text'), row('Hello'), 'Hello'],
    [field('text'), row(null), ''],
    [field('number'), row(1234.5), '1,234.5'],
    [field('number', { digits: 2 }), row(3), '3.00'],
    [field('money', { currency: 'EUR' }), row(1200), '€1,200.00'],
    [field('money', { currency: 'boats' }), row(2), '2.00'],
    [field('percent'), row(0.125), '12.5%'],
    [field('progress'), row(40), '40%'],
    [field('status'), row('doing'), 'In progress'],
    [field('one_of'), row('gone'), 'gone'],
    [field('several_of'), row(['boat', 'doing']), 'Boat, In progress'],
    [field('checkbox'), row(true), 'Yes'],
    [field('person', { many: true }), row(['dana', 'lee']), 'Dana, Lee'],
    [field('date'), row('2026-12-24'), '24 Dec'],
    [field('date'), row('tomorrow'), 'tomorrow'],
    [field('date', { range: true }), row('2026-12-24', { x__end: '2027-01-02' }), '24 Dec to 2 Jan 2027'],
    [field('date', { time: true }), row(Date.UTC(2026, 11, 24, 14)), '24 Dec, 15:00'],
    [field('relation'), row(['node:a#row/1', 'node:b']), 'Harbor, No access'],
    [field('files'), row(['b1', 'b2'], { x__about: { b1: { name: 'plan.pdf' } } }), 'plan.pdf, File'],
    [field('counter', { prefix: 'T-' }), row(12), 'T-12'],
    [field('formula', { gives: 'number', show: 'percent' }), row(0.5), '50%'],
    [field('formula', { gives: 'yes' }), row(false), 'No'],
    [field('rollup', { gives: 'list' }), row(['a', 'b']), 'a, b'],
  ];
  for (const [one, value, text] of says) assert.equal(say(one, value, names), text, one.type);
});

test('another program gets numbers and days it can read', () => {
  assert.equal(sayPlain(field('money', { currency: 'EUR' }), row(1200.5), names), '1200.5');
  assert.equal(sayPlain(field('date'), row('2026-12-24'), names), '2026-12-24');
  assert.equal(sayPlain(field('date', { time: true }), row(Date.UTC(2026, 11, 24, 14, 5)), names), '2026-12-24 15:05');
  assert.equal(sayPlain(field('counter', { prefix: 'T-' }), row(12), names), 'T-12');
  assert.equal(sayToEdit(field('percent'), row(0.07), names), '7%');
  assert.equal(sayToEdit(field('number'), row(1234.5), names), '1234.5');
});

test('a block survives lines, tabs and quotes in a cell', () => {
  const block = [['a', 'two\nlines', 'a "word"'], ['', 'a\ttab', '5"']];
  assert.deepEqual(readBlock(sayBlock(block)), block);
  assert.deepEqual(readBlock('1\t2\r\n3\t4\r\n'), [['1', '2'], ['3', '4']]);
  assert.deepEqual(readBlock('5" pipe\tx'), [['5" pipe', 'x']], 'a quote in the middle is a quote');
  assert.deepEqual(readBlock(''), [['']]);
});
