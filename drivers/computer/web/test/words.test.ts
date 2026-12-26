import assert from 'node:assert/strict';
import { test } from 'node:test';
import type { NodeRecord, Program } from '@node-black/client';
import { aboutOf, forWhom, inShort, long, memory, pairs, tagsIn, thereOf } from '../src/words.ts';

const record = (fields: Record<string, unknown>) => ({ kind: 'about', id: 'it', fields }) as unknown as NodeRecord;

test('whatever a computer says about itself can be shown', () => {
  const it = aboutOf(record({ version: 'Ubuntu 24.04', cores: 16, memory: 64 * 2 ** 30, gives: { cores: 4, to: { jobs: ['*'], terminal: 'sam' } } }));
  assert.equal(inShort(it), 'Ubuntu 24.04, 16 cores, 64 GB');
  assert.deepEqual(it.gives?.to, { jobs: ['*'], terminal: [] });
  // Nothing, or nonsense.
  assert.equal(inShort(aboutOf(undefined)), '');
  assert.equal(inShort(aboutOf(record({ version: 5, cores: 'many', gives: 'all', own: [1, 'x'] }))), '');
});

test('for whom something is, in words', () => {
  const name = (handle: string) => handle.toUpperCase();
  assert.deepEqual([[], ['*'], ['sam', '*'], ['sam'], ['sam', 'lee'], ['sam', 'lee', 'kim']].map((to) => forWhom(to, name)), ['Off', 'Everybody with Write', 'Everybody with Write', 'SAM', 'SAM and LEE', 'SAM and 2 others']);
  assert.equal(forWhom(undefined, name), 'Off');
});

test('whether it is there', () => {
  const program = (some: Partial<Program>) => ({ ref: 'node:a', joined: true, here: false, since: null, why: null, uses: [], ...some }) as Program;
  const ago = () => 'an hour ago';
  assert.equal(thereOf(program({ here: true }), ago)?.text, 'Connected');
  assert.equal(thereOf(program({ joined: false }), ago)?.text, 'Nothing joined yet');
  assert.equal(thereOf(program({ since: 5 }), ago)?.text, 'Not connected, last seen an hour ago');
});

test('names and values, one in each line', () => {
  assert.deepEqual(pairs('A=1\n\nB_2=x=y '), { values: { A: '1', B_2: 'x=y ' } });
  for (const wrong of ['A', '=1', '1A=2', 'A B=1']) assert.ok('wrong' in pairs(wrong), wrong);
});

test('short words for amounts', () => {
  assert.deepEqual([4_000, 130_000, 120_000, 11_100_000].map((time) => long(0, time)), ['4 s', '2 min 10 s', '2 min', '3 h 5 min']);
  assert.deepEqual([512 * 2 ** 20, 1.5 * 2 ** 30].map(memory), ['512 MB', '1.5 GB']);
  assert.deepEqual(tagsIn(' GPU, office gpu '), ['gpu', 'office']);
});
