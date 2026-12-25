import assert from 'node:assert/strict';
import { test } from 'node:test';
import type { Only } from '@node-black/client';
import { BLOCK, blockOf, blockQuery, blocksIn, kept, MOST, newer, older, readSaid, readSigns, shows, startAt, type Stretch } from '../src/model.ts';

const LAST = 100_000;

test('it begins at the end, or around what somebody came for', () => {
  assert.deepEqual(startAt('end', LAST), { from: blockOf(LAST) - 1, to: 'end' });
  assert.deepEqual(startAt('end', 3), { from: 0, to: 'end' });
  assert.deepEqual(startAt('end', 0), { from: 0, to: 'end' });
  assert.deepEqual(startAt(50_020, LAST), { from: 999, to: 1001 });
  // Close to the end it goes along with what is written.
  assert.deepEqual(startAt(LAST - 20, LAST), { from: blockOf(LAST) - 2, to: 'end' });
});

test('going up and down never leaves a hole, keeps a few hundred, and reaches both ends', () => {
  let at: Stretch = startAt('end', LAST);
  let before = blocksIn(at, LAST);
  for (let i = 0; i < 2100; i++) {
    at = older(at, LAST);
    const now = blocksIn(at, LAST);
    assert.ok(now.length <= MOST);
    // Most of what was in sight is still there, so there is something to hold on to.
    assert.ok(now.filter((one) => before.includes(one)).length >= Math.min(before.length, MOST - 1));
    before = now;
  }
  assert.equal(at.from, 0);
  assert.notEqual(at.to, 'end');
  for (let i = 0; i < 2100; i++) at = newer(at, LAST);
  assert.equal(at.to, 'end');
  assert.equal(blocksIn(at, LAST).at(-1), blockOf(LAST));
});

test('hundreds of new messages do not pile up', () => {
  const at = startAt('end', 100);
  assert.deepEqual(kept(at, 120), at);
  const later = kept(at, 100 + BLOCK * 20);
  assert.equal(blocksIn(later, 100 + BLOCK * 20).length, MOST);
});

test('blocks touch and do not overlap', () => {
  for (const block of [0, 7, 1999]) {
    const tests = (of: number) => (blockQuery(of).only ?? []) as Only[];
    const [[, below], [atLeast]] = [tests(block), tests(block + 1)];
    assert.deepEqual([below?.is, below?.value], ['below', (block + 1) * BLOCK]);
    assert.deepEqual([atLeast?.is, atLeast?.value], ['at_least', (block + 1) * BLOCK]);
  }
});

test('a deleted message stays only while a thread hangs from it', () => {
  const said = (fields: Record<string, unknown>) => readSaid({ kind: 'message', id: 'm', fields: { n: 1, line: 1, from: 'sam', at: 0, text: '', ...fields } });
  assert.equal(shows(said({ text: 'hi' })), true);
  assert.equal(shows(said({ gone: 5 })), false);
  assert.equal(shows(said({ gone: 5, replies: 2 })), true);
});

test('signs keep the order they were first used in', () => {
  const sign = (id: string, emoji: string, user: string, at: number) => ({ kind: 'reaction', id, fields: { message: 'm1', emoji, user, at, n: 1 } });
  const signs = readSigns([sign('c', '🎉', 'lee', 3), sign('a', '👍', 'dana', 2), sign('b', '🎉', 'sam', 1)]);
  assert.deepEqual(signs.get('m1'), [{ sign: '🎉', who: ['sam', 'lee'] }, { sign: '👍', who: ['dana'] }]);
});
