import assert from 'node:assert/strict';
import { test } from 'node:test';
import type { Entry, NodeRecord, Status } from '@node-black/client';
import { inFull, isNew, listOf, moved, newIn, nextTo, sectionsOf, type Talk, talkOf, withPeople } from '../src/list.ts';

const names: Record<string, string> = { sam: 'Sam', dana: 'Dana', lee: 'Lee' };
const status = (unread = 0, mentions = 0, more: { threads?: number; quiet?: number } = {}): Status =>
  ({ health: 'fine', stats: [{ id: 'unread', name: '', count: unread }, { id: 'mentions', name: '', count: mentions }, { id: 'threads', name: '', count: more.threads ?? 0 }, { id: 'quiet', name: '', count: more.quiet ?? 0 }] });
function talk(id: string, { folder = 'crew', above = 'projects', fields = {}, is = status(), at = 0, kind = 'channel' }: { folder?: string; above?: string; fields?: Record<string, unknown>; is?: Status; at?: number; kind?: string } = {}): Talk {
  const node = { ref: `node:${id}`, name: id, kind, changed: at, above: [{ ref: `node:${above}`, name: above }, { ref: `node:${above}-${folder}`, name: folder }] } as unknown as Entry;
  return talkOf(node, { kind: 'about', id: 'about', fields } as NodeRecord, is, 'sam', (one) => names[one] ?? one);
}
const direct = (id: string, people: string[], more: { is?: Status; at?: number } = {}) => talk(id, { ...more, kind: 'direct', folder: 'Messages', fields: { people } });
const shown = (list: ReturnType<typeof listOf>) => list.map(({ talk: one, under }) => `${under}: ${one.name}`);

test('whoever is meant comes first, then what is new, then people and folders', () => {
  const all = [talk('weather'), talk('harbor', { is: status(4) }), talk('launch', { is: status(9, 1) }), direct('a', ['sam', 'dana'], { is: status(1) }), direct('b', ['lee', 'sam'], { at: 5 })];
  assert.deepEqual(shown(listOf(all)), ['New: Dana', 'New: launch', 'New: harbor', 'People: Lee', 'crew: weather']);
});

test('the open one keeps its place, whatever happens in it', () => {
  const [before, read] = [talk('harbor', { is: status(4) }), talk('harbor')];
  const rest = [talk('general'), talk('weather', { is: status(1) })];
  assert.deepEqual(shown(listOf([...rest, before])), ['New: harbor', 'New: weather', 'crew: general']);
  assert.deepEqual(shown(listOf([...rest, read], { id: 'harbor', rank: 2 })), ['New: harbor', 'New: weather', 'crew: general']);
  // Also among those that are new: it was a mention, and is one no more.
  assert.deepEqual(shown(listOf([talk('a', { is: status(1) }), read], { id: 'harbor', rank: 1 })), ['New: harbor', 'New: a']);
  assert.deepEqual(shown(listOf([...rest, read])), ['New: weather', 'crew: general', 'crew: harbor']);
  assert.deepEqual(shown(listOf([...rest, before], { id: 'harbor', rank: 3 })), ['New: weather', 'crew: general', 'crew: harbor']);
});

test('a folder has its own channel first, then the order an Admin gave, then sections', () => {
  const all = [talk('b', { fields: { position: 1 } }), talk('a', { fields: { position: 2 } }), talk('own', { fields: { main: true, position: 9 } }), talk('added later'), talk('regatta', { fields: { section: 'Summer', position: 0 } })];
  assert.deepEqual(shown(listOf(all)), ['crew: own', 'crew: b', 'crew: a', 'crew: added later', 'Summer in crew: regatta']);
  assert.deepEqual(sectionsOf(all, 'node:projects-crew'), ['Summer']);
  // Two folders with one name say which they are.
  assert.deepEqual(shown(listOf([talk('x'), talk('y', { above: 'archive' })])), ['archive/crew: y', 'projects/crew: x']);
});

test('where two channels have one name, each says its folder', () => {
  const all = inFull([talk('chat'), talk('chat', { folder: 'launch' }), talk('harbor'), direct('a', ['dana'])]);
  assert.deepEqual(all.map((one) => one.full), ['crew / chat', 'launch / chat', 'harbor', 'Dana']);
  assert.deepEqual(all.map((one) => one.name), ['chat', 'chat', 'harbor', 'Dana']);
});

test('somebody who wants to hear nothing hears nothing', () => {
  assert.deepEqual(newIn(status(9, 3, { quiet: 1 }), true), { unread: 0, calls: 0, quiet: true });
  assert.deepEqual(newIn(status(2, 0, { threads: 1 }), true), { unread: 3, calls: 3, quiet: false });
  assert.equal(isNew(newIn(status(0, 0, { threads: 1 }), false)), true);
  assert.equal(isNew(newIn(undefined, false)), false);
});

test('next and before go around, and can pass over what is read', () => {
  const list = listOf([talk('a', { is: status(1) }), talk('b'), talk('c', { is: status(2) }), talk('d')]);
  assert.deepEqual(list.map(({ talk: one }) => one.id), ['a', 'c', 'b', 'd']);
  assert.equal(nextTo(list, 'd', 1, false)?.id, 'a');
  assert.equal(nextTo(list, 'a', -1, false)?.id, 'd');
  assert.equal(nextTo(list, 'b', 1, true)?.id, 'a');
  assert.equal(nextTo(list, undefined, 1, false)?.id, 'a');
  assert.equal(nextTo(list, undefined, -1, false)?.id, 'd');
  assert.equal(nextTo(listOf([talk('a')]), 'a', 1, false), undefined);
  assert.equal(nextTo(listOf([talk('a'), talk('b')]), 'a', 1, true), undefined);
});

test('moving a channel changes only the numbers that have to be others', () => {
  const all = [talk('a'), talk('b'), talk('c'), talk('own', { fields: { main: true } }), talk('else', { folder: 'other' })];
  const does = (list: readonly Talk[], id: string, step: 1 | -1) => moved(list, list.find((one) => one.id === id) as Talk, step).map((one) => `${one.talk.id} ${one.position}`);
  // The first time all of them get a number.
  assert.deepEqual(does(all, 'c', -1), ['a 1', 'c 2', 'b 3']);
  const placed = ['a', 'c', 'b'].map((id, i) => talk(id, { fields: { position: i + 1 } }));
  assert.deepEqual(does(placed, 'c', 1), ['b 2', 'c 3']);
  assert.deepEqual(does(placed, 'a', -1), []);
  assert.deepEqual(does(all, 'own', 1), []);
});

test('a conversation is found by exactly its people', () => {
  const all = [direct('a', ['sam', 'dana', 'lee']), direct('b', ['sam', 'dana']), direct('c', ['sam'])];
  assert.equal(withPeople(all, ['dana'])?.id, 'b');
  assert.equal(withPeople(all, ['lee', 'dana'])?.id, 'a');
  assert.equal(withPeople(all, ['lee']), undefined);
  assert.equal(withPeople(all, [])?.name, 'Sam');
});
