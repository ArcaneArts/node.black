import assert from 'node:assert/strict';
import { test } from 'node:test';
import type { NodeRecord } from '@node-black/client';
import type { Values } from '@node-black/ui';
import { gist, inWords, namedFiles, numberIn, pathOf, type Says } from '../src/answers.ts';
import { readKept, writeKept } from '../src/cookie.ts';
import { askedNow, given, holds, type Question, type Test, testsFor } from '../src/model.ts';
import { choicesFrom, condition, ifFrom, ifTo } from '../src/setup.ts';

const ask = (id: string, more: Partial<Question> = {}): Question => ({ id, label: id, type: 'text', ...more });
const coming = ask('coming', { type: 'yes_no', must: true });
const colors = ask('colors', { type: 'several_of', options: [{ id: 'r', name: 'Red' }, { id: 'b', name: 'Blue' }] });

test('the same tests hold here as in the driver', () => {
  const so = (is: Test, value: unknown, wanted?: unknown) => holds({ question: 'q', is, value: wanted }, { q: value });
  assert.deepEqual([so('is', ' Fish', 'fish'), so('is', 2, 2), so('is', undefined, false), so('is', undefined, true), so('is_not', 'a', 'b')], [true, true, true, false, true]);
  assert.deepEqual([so('has', ['r'], 'r'), so('has', 'r', 'r'), so('above', 3, 2), so('above', '2026-12-25', '2026-12-24'), so('below', undefined, 2)], [true, false, true, true, false]);
  assert.deepEqual([so('filled', []), so('filled', false), so('empty', '  ')], [false, true, true]);
});

test('what is not asked does not count, and is not sent', () => {
  const all = [coming, ask('food', { show: { question: 'coming', is: 'is', value: true } }), ask('fish', { show: { question: 'food', is: 'filled' } }), ask('why', { need: { question: 'coming', is: 'is', value: false } })];
  const ids = (answers: object) => askedNow(all, answers as Record<string, unknown>).map((one) => `${one.question.id}${one.needed ? '!' : ''}`);
  assert.deepEqual(ids({ coming: true, food: 'soup' }), ['coming!', 'food', 'fish', 'why']);
  // The soup is still in the form, and is not asked for any more.
  assert.deepEqual(ids({ coming: false, food: 'soup', fish: 'cod' }), ['coming!', 'why!']);
  assert.deepEqual(given(all, { coming: false, food: 'soup', why: '' }), { coming: false });
});

test('a condition is set up and read back', () => {
  const amount = ask('amount', { type: 'number' });
  for (const when of [{ question: 'coming', is: 'is', value: false }, { question: 'amount', is: 'above', value: 3 }, { question: 'colors', is: 'has', value: 'r' }, { question: 'colors', is: 'filled' }] as const) {
    assert.deepEqual(ifFrom(ifTo(when, 'show'), 'show', [coming, amount, colors]), when);
  }
  assert.equal(ifFrom({}, 'show', [coming]), null);
  const fields = (values: Values) => condition('show', 'Only if', [coming, colors], values).map((one) => one.id);
  assert.deepEqual(fields({}), ['show_question']);
  assert.deepEqual(fields({ show_question: 'coming' }), ['show_question', 'show_value_coming']);
  assert.deepEqual(fields({ show_question: 'colors', show_is_colors: 'filled' }), ['show_question', 'show_is_colors']);
  // The first test counts until somebody chooses another.
  assert.deepEqual(ifFrom({ show_question: 'colors', show_value_colors: 'b' }, 'show', [colors]), { question: 'colors', is: 'has', value: 'b' });
  assert.ok(testsFor(ask('x', { type: 'files' })).every((one) => one.is === 'filled' || one.is === 'empty'));
});

test('a choice that is renamed in its place stays the same one', () => {
  const [red, blue] = colors.options!;
  assert.deepEqual(choicesFrom('Red\n\n Navy ', colors.options), [red, { id: 'b', name: 'Navy' }]);
  assert.deepEqual(choicesFrom('Blue\nRed', colors.options), [blue, red]);
  assert.deepEqual(choicesFrom('Red\nBlue\nGreen', colors.options), [red, blue, 'Green']);
});

test('an answer has a name, a path and files of its own', () => {
  const says: Says = { weekday: () => 'Mon', clock: () => '9:00', fromDate: () => 0 };
  const files = [{ blob: '1', name: 'a.txt' }, { blob: '2', name: 'A.txt' }, { blob: '3', name: 'b.txt' }];
  const answer = { kind: 'answer', id: 'x', fields: { at: 1_798_128_000, label: 'Rosa Blum', asked: [ask('name'), colors, ask('papers', { type: 'files' })], values: { name: 'Rosa Blum', colors: ['r', 'b'], papers: files } } } as unknown as NodeRecord;
  assert.equal(numberIn(`${pathOf(answer)}/a.txt`), 1_798_128_000);
  assert.equal(numberIn('no number here!'), null);
  assert.deepEqual(namedFiles(answer).map((one) => one.free), ['a.txt', '2 A.txt', 'b.txt']);
  assert.equal(gist(answer, says), 'Red, Blue · a.txt, A.txt, b.txt');
  assert.equal(inWords(coming, false, says), 'No');
});

test('a browser remembers an answer for this link only, and for an hour', () => {
  const kept = { answer: 'c1', key: 'k2' };
  const text = writeKept(kept, 3_600_000, '/open/link_a', 0, true);
  assert.equal(text, 'nbk_answer=c1.k2; Path=/open/link_a; Max-Age=3600; SameSite=Strict; Secure');
  assert.deepEqual(readKept('other=1; nbk_answer=c1.k2'), kept);
  assert.equal(readKept('nbk_answer='), null);
});
