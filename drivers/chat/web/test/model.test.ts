import assert from 'node:assert/strict';
import { test } from 'node:test';
import type { Only } from '@node-black/client';
import { aboutCall, BLOCK, blockOf, blockQuery, blocksIn, inShort, kept, linkedIn, MOST, newer, older, readSaid, readSigns, shows, startAt, type Stretch } from '../src/model.ts';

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

test('cards are for things in this organization, and for nothing else', () => {
  const here = 'https://boats.example';
  const of = (text: string) => linkedIn(text, here);
  assert.deepEqual(of('[launch](node:launch) and [@Dana](node:dana) and ![boat](node:boat)'), ['node:launch']);
  assert.deepEqual(of(`Look at ${here}/node/k29x, or (${here}/at/projects/low%20tide.jpg?as=rows).`), ['node:k29x', '/projects/low tide.jpg']);
  assert.deepEqual(of(`[there](${here}/at/projects)`), ['/projects']);
  assert.deepEqual(of('https://boats.example.evil/node/k29x https://elsewhere.example/at/x'), []);
  assert.deepEqual(of('`[code](node:a)` and\n```\n[more](node:b)\n```\n[real](node:c)'), ['node:c']);
  assert.deepEqual(of('[a](node:a) [b](node:b) [a](node:a) [c](node:c) [d](node:d)'), ['node:a', 'node:b', 'node:c']);
  assert.deepEqual(of(`${here}/at/%E0%A4%A ${here}/apps/chat [m](node:harbor#message/m5)`), []);
});

test('files of a message, also when somebody wrote nonsense', () => {
  const said = readSaid({ kind: 'message', id: 'm', fields: { files: ['node:a', 3], blobs: ['b1', 'b2'], attached: [{ name: 'plan.png', bytes: 9, width: 4, height: 3 }], pinned: 5, pinned_by: 'lee' } });
  assert.deepEqual(said.files, ['node:a']);
  assert.deepEqual(said.attached.map((one) => [one.blob, one.name, one.width]), [['b1', 'plan.png', 4], ['b2', 'A file', undefined]]);
  assert.equal(said.pinnedBy, 'lee');
  assert.deepEqual([inShort({ ...said, text: '**Yes**' }), inShort({ ...said, files: [], attached: said.attached.slice(0, 1) }), inShort(said)], ['Yes', 'plan.png', '3 files']);
});

test('a call that is over says who was there, and for how long', () => {
  const names: Readonly<Record<string, string>> = { mika: 'Mika', dana: 'Dana', jo: 'Jo' };
  const say = (minutes: number, ...people: string[]) => {
    const { call } = readSaid({ kind: 'message', id: 'c1', fields: { from: 'mika', n: 1, line: 1, at: 0, text: '', call: { started: 1000, ended: 1000 + minutes * 60_000, people: people.map((user) => ({ user, time: 1 })) } } });
    assert.ok(call);
    return aboutCall(call, 'mika', (id) => names[id] ?? 'somebody');
  };
  assert.equal(say(0.2, 'mika', 'dana'), 'called, less than a minute, with Dana');
  assert.equal(say(12, 'mika', 'dana', 'jo'), 'called, 12 min, with Dana and Jo');
  assert.equal(say(125, 'mika', 'dana'), 'called, 2 h 5 min, with Dana');
  assert.equal(say(1, 'mika'), 'called, and nobody answered');
  assert.equal(readSaid({ kind: 'message', id: 'm1', fields: { from: 'mika', text: 'hello' } }).call, undefined);
  // Whatever stands there, the page goes on.
  assert.deepEqual(readSaid({ kind: 'message', id: 'm2', fields: { call: { people: ['x', null, {}] } } }).call, { time: 0, people: [] });
});
