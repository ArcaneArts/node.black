import assert from 'node:assert/strict';
import { test } from 'node:test';
import { Steps } from '../src/undo.ts';

/** Says what is there after each step, such as `ab`. */
function open() {
  let there = '';
  const steps = new Steps();
  const add = (name: string, done: Promise<unknown> = Promise.resolve()) => steps.do(() => { there += name; return { undo: () => { there = there.replace(name, ''); }, done }; });
  return { steps, add, there: () => there };
}

test('back and forth, and something new ends the way forward', () => {
  const { steps, add, there } = open();
  add('a');
  add('b');
  steps.undo();
  steps.undo();
  assert.deepEqual([there(), steps.undo()], ['', false]);
  steps.redo();
  assert.equal(there(), 'a');
  add('c');
  assert.deepEqual([steps.redo(), there()], [false, 'ac']);
});

test('after Undo in a notice, the key takes the step before', () => {
  const { steps, add, there } = open();
  add('a');
  const { undo } = add('b');
  undo();
  undo();
  assert.equal(there(), 'a');
  steps.undo();
  assert.equal(there(), '');
  steps.redo();
  steps.redo();
  assert.equal(there(), 'ab');
});

test('what was refused is not a step', async () => {
  const { steps, add, there } = open();
  add('a');
  add('b', Promise.reject(new Error('refused')));
  await new Promise((done) => setTimeout(done, 0));
  steps.undo();
  assert.equal(there(), 'b', 'the key went past the one that was refused');
});
