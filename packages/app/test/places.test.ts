// Pinned and Recent, without a screen.

import assert from 'node:assert/strict';
import { test } from 'node:test';
import { movedTo, type Pinned, pinnedIn, placesOf, toldApart } from '../src/pins.ts';

const order = (values: Readonly<Record<string, unknown>>) => pinnedIn(values).map((one) => one.ref.replace('node:', '')).join(' ');
const kept = (all: readonly Pinned[]) => Object.fromEntries(all.map((one) => [one.ref.replace('node:', 'pins/'), one.at]));

test('what is pinned stands by its number, and the same on every device', () => {
  assert.equal(order({ 'pins/b': 2, 'pins/a': 1, 'colors/contrast': true, 'pins/x': 'nonsense', 'pins/c': 1.5 }), 'a c b');
  assert.equal(order({ 'pins/b': 1, 'pins/a': 1 }), order({ 'pins/a': 1, 'pins/b': 1 }));
});

test('moving one changes only that one, wherever it goes', () => {
  const start = { 'pins/a': 1, 'pins/b': 2, 'pins/c': 3, 'pins/d': 4 };
  const go = (id: string, to: number) => {
    const change = movedTo(pinnedIn(start), `node:${id}`, to);
    assert.deepEqual(Object.keys(change), [`pins/${id}`]);
    return order({ ...start, ...change });
  };
  assert.equal(go('d', 0), 'd a b c');
  assert.equal(go('a', 3), 'b c d a');
  assert.equal(go('a', 1), 'b a c d');
  assert.equal(go('c', 1), 'a c b d');
});

test('moving back and forth a thousand times never loses the order', () => {
  let now: Readonly<Record<string, unknown>> = { 'pins/a': 1, 'pins/b': 2, 'pins/c': 3 };
  let wanted = ['a', 'b', 'c'];
  for (let i = 0; i < 1000; i += 1) {
    // Always between the other two, so the numbers get closer and closer.
    const id = wanted[i % 2 === 0 ? 0 : 2] ?? '';
    now = { ...now, ...movedTo(pinnedIn(now), `node:${id}`, 1) };
    wanted = [...wanted.filter((one) => one !== id)];
    wanted.splice(1, 0, id);
    assert.equal(order(now), wanted.join(' '), `step ${i}`);
  }
  assert.deepEqual(Object.keys(kept(pinnedIn(now))).length, 3);
});

test('two devices that were offline can each move and pin something', () => {
  const start = { 'pins/a': 1, 'pins/b': 2, 'pins/c': 3 };
  const phone = movedTo(pinnedIn(start), 'node:c', 0);
  const laptop = { 'pins/d': 4 };
  assert.equal(order({ ...start, ...phone, ...laptop }), 'c a b d');
});

test('a folder somebody only came through is not a place they were at', () => {
  const [top, projects, api] = [{ ref: 'node:top' }, { ref: 'node:projects' }, { ref: 'node:api' }];
  const brief = { ref: 'node:brief', kind: 'note', above: [top, projects, api] };
  const inApi = { ref: 'node:api', kind: 'folder', above: [top, projects] };
  const inProjects = { ref: 'node:projects', kind: 'folder', above: [top] };
  const call = { ref: 'node:call', kind: 'calendar', above: [top, projects, api] };
  const refs = (all: readonly { ref: string }[]) => all.map((one) => one.ref.replace('node:', '')).join(' ');
  assert.equal(refs(placesOf([brief, inApi, inProjects], () => false)), 'brief');
  // They went back up and stayed there.
  assert.equal(refs(placesOf([inApi, brief, inProjects], () => false)), 'api brief');
  // It is pinned and stands elsewhere. The way to it is still only a way.
  assert.equal(refs(placesOf([call, inApi, brief], (one) => one === call)), 'brief');
});

test('two places with the same name say which folder they are in, and nobody else does', () => {
  const at = (ref: string, name: string, ...above: string[]) => ({ ref, name, above: above.map((one) => ({ name: one })) });
  const all = [at('a', 'chat', 'Tidewater', 'launch'), at('b', 'chat', 'Tidewater', 'booking'), at('c', 'harbor', 'crew'), at('d', 'plan'), at('e', 'plan', 'x')];
  assert.deepEqual([...toldApart(all).values()], ['launch / chat', 'booking / chat', 'harbor', 'plan', 'x / plan']);
  // The same one twice is not two.
  assert.deepEqual([...toldApart([at('a', 'chat', 'launch'), at('a', 'chat', 'launch')]).values()], ['chat']);
});
