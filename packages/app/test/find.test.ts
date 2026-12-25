import type { Hit } from '@node-black/client';
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { load } from './load.ts';

const { partFor, partsOf, readTyped, writeTyped } = await load<typeof import('../src/find/typed.ts')>('/src/find/typed.ts');
const { once, saidBy, wordsIn } = await load<typeof import('../src/find/lines.ts')>('/src/find/lines.ts');
const { placeOf } = await load<typeof import('../src/find/place.ts')>('/src/find/place.ts');
const { readRoute, toSearch } = await load<typeof import('../src/route.ts')>('/src/route.ts');

test('what is typed becomes the same choices that can be clicked', () => {
  assert.deepEqual(readTyped('harbor from:dana has:file plan'), { words: 'harbor plan', on: { from: 'from:dana', has: 'has:file' } });
  assert.deepEqual(readTyped('BY:"Dana Reyes" type:inbox since:2026-12'), { words: '', on: { from: 'BY:"Dana Reyes"', kind: 'type:inbox', when: 'since:2026-12' } });
  assert.deepEqual(readTyped('is:comments boats'), { words: 'boats', on: { kind: 'is:comments' } });
  // These have no choice, so they stay where they were typed.
  for (const text of ['to:lee', '-from:dana', '-draft', '"from:dana now"', 'is:done', 'on:tuesday', 'from:', 'https://x.example/a', 'node:k29x', 'at 10:30', 'constructor:x']) assert.deepEqual(readTyped(text), { words: text, on: {} }, text);
  // Two of the same both count.
  assert.deepEqual(readTyped('after:2026-11 before:2026-12'), { words: 'before:2026-12', on: { when: 'after:2026-11' } });
});

test('a word becomes a choice once it is finished', () => {
  assert.deepEqual(readTyped('boats from:da', { typing: true }), { words: 'boats from:da', on: {} });
  assert.deepEqual(readTyped('boats from:dana ', { typing: true }), { words: 'boats ', on: { from: 'from:dana' } });
  assert.equal(readTyped('two words ', { typing: true }).words, 'two words ');
});

test('the same search has the same address, and comes back from it', () => {
  const same = ['has:file  from:dana harbor', 'harbor from:dana has:file', ' from:dana harbor has:file '].map((text) => writeTyped(readTyped(text)));
  assert.deepEqual(new Set(same), new Set(['harbor from:dana has:file']));
  for (const text of ['"harbor master" -draft', 'plan & more?=#', 'Zoë 東京 100%', 'from:"Dana Reyes"']) {
    const at = readRoute(toSearch(text, 'node:k29x'));
    assert.deepEqual([at.is === 'page' && at.page, at.query.get('q'), at.query.get('in')], ['search', text, 'node:k29x']);
    assert.equal(writeTyped(readTyped(text)), text);
  }
  assert.equal(toSearch(), '/search');
  assert.deepEqual(partsOf(partFor('from', 'Dana "D" Reyes')), ['from', 'Dana D Reyes']);
});

test('a result opens at the words that were found', () => {
  const hit = { text: '…asks the harbor master, or Lee', marks: [[10, 16], [17, 23], [28, 31]], at: 400, page: { number: 3, name: 'Page 3' } } as unknown as Hit;
  assert.deepEqual(Object.fromEntries(new URLSearchParams(wordsIn(hit))), { find: 'harbor master', near: '410', page: '3' });
  assert.equal(wordsIn({ ...hit, marks: [] }), '', 'found by its name');
  assert.equal(wordsIn({ ...hit, marks: [[0, 1]], at: 0, page: null }), 'find=%E2%80%A6');
});

test('the words are found again where they were, also across the end of a line', () => {
  const text = 'The harbor master. The harbor\nmaster (again). The harbor.';
  const at = (words: string, near: number) => { const place = placeOf(text, words, near); return place && [place.from, text.slice(place.from, place.to)]; };
  assert.deepEqual(at('harbor master', 0), [4, 'harbor master']);
  assert.deepEqual(at('harbor master', 40), [23, 'harbor\nmaster']);
  assert.deepEqual(at('harbor', 1000), [text.lastIndexOf('harbor'), 'harbor']);
  assert.deepEqual([at('(again)', 0)?.[1], at('lighthouse', 0), at('  ', 0)], ['(again)', null, null]);
});

test('two comments in one conversation are one result', () => {
  const hits = ['node:a#_talk/t1', 'node:b', 'node:a#_talk/t1', 'node:a#_talk/t2'].map((ref, i) => ({ ref, title: String(i) })) as unknown as Hit[];
  assert.deepEqual(once(hits).map((one) => one.title), ['0', '1', '3']);
});

test('a message is shown as what somebody said, and a mail by its subject', () => {
  const by = { id: 'dana', name: 'Dana', avatar: false };
  const said = { by, from: null, title: 'The harbor office called. They want the two old pontoons gone before the ice', title_marks: [[4, 10]], text: 'The harbor office called. They want the two old pontoons gone before the ice comes.', marks: [[4, 10]] } as unknown as Hit;
  assert.deepEqual(saidBy(said), { name: 'Dana', text: said.text, textMarks: said.marks });
  assert.equal(saidBy({ ...said, title: 'Winter storage' }).name, 'Winter storage');
  assert.equal(saidBy({ ...said, by: null, from: 'Mika Holm <mika@holm.example>', title: 'Two bookings', text: 'Two bookings, one boat' }).name, 'Mika Holm');
});
