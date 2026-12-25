import type { Said } from '@node-black/client';
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { load } from './load.ts';

const { naming } = await load<typeof import('../src/node-screen.tsx')>('/src/node-screen.tsx');
const { bytesOf, opens, sorted } = await load<typeof import('../src/tree/rows.ts')>('/src/tree/rows.ts');

const said = (text: string, values: Said['values'] = {}): Said => ({ id: 'one', text, values, holds: {}, who: null });
/** The words with their values in place, as the screen writes them. */
const read = (all: readonly Said[]) => all.map((one) => one.text.replace(/\{(\w+)\}/g, (_, name: string) => String(one.values[name]))).join(', ');

test('in a folder, a line says which thing it was', () => {
  const changed = naming([said('changed it')], 'launch brief.md');
  assert.equal(read(changed.text), 'changed launch brief.md');
  assert.equal(changed.about, undefined);
  assert.equal(read(naming([said('moved it to {folder}', { folder: 'launch' })], 'prices.csv').text), 'moved prices.csv to launch');
  // Where the words have no place for it, it stands below.
  assert.equal(naming([said('commented')], 'launch brief.md').about, 'launch brief.md');
  // It is named already.
  assert.equal(naming([said('put {name} in the trash', { name: 'old.csv' })], 'old.csv').about, undefined);
});

test('what somebody wrote is not taken for "it"', () => {
  const { text, about } = naming([said('opened pull request {id}, {title}', { id: 4, title: 'Say it in the letter' })], 'boathouse');
  assert.equal(read(text), 'opened pull request 4, Say it in the letter');
  assert.equal(about, 'boathouse');
  assert.equal(read(naming([said('changed it')], 'what {is} $& it.md').text), 'changed what {is} $& it.md');
});

test('comments do not make a folder of a file, and a link is not empty', () => {
  const entry = (name: string, more: object) => ({ name, kind: 'file', level: 'read', holds_nodes: false, inside: null, total: 1, bytes: 1, ...more }) as Parameters<typeof opens>[0];
  const [noted, folder, link] = [entry('a.md', { inside: 6 }), entry('z', { kind: 'folder', holds_nodes: true }), entry('b', { kind: 'link', total: 0, bytes: null })];
  assert.equal(opens(noted), false);
  assert.equal(opens(folder), true);
  assert.deepEqual(sorted([link, noted, folder], { by: 'name', down: false }).map((one) => one.name), ['z', 'a.md', 'b']);
  assert.equal(bytesOf(link), null);
});
