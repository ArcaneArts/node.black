import assert from 'node:assert/strict';
import { test } from 'node:test';
import { Text } from '@codemirror/state';
import { between } from '../src/between.ts';
import { dice } from './dice.ts';

const json = (old: string, now: string) => JSON.stringify(between(old, now).toJSON());

test('something new goes between words and lines', () => {
  assert.equal(json('a <b><c>', 'a <b><x><c>'), '[5,[0,"<x>"],3]');
  assert.equal(json('<Kim><Sam>', '<Sam>'), '[[5],5]');
  assert.equal(json('> ab<Sam>', '><Kim><Lee><Sam>'), '[[4,"><Kim><Lee>"],5]');
  // The last letter is the same by chance.
  assert.equal(json('some old words\n<Kim0>', 'all is new\n<Sam4><Kim78>'), '[[4,"all"],1,[3,"is"],1,[5,"new"],1,[6,"<Sam4><Kim78>"]]');
  assert.equal(json('<ab><cd>', '<ef><gh>'), '[[8,"<ef><gh>"]]');
  assert.equal(json('one\n\ntwo', 'one\n\nnew\n\ntwo'), '[5,[0,"new","",""],3]');
  assert.equal(json('x **a** b', 'x **a** **a** b'), '[8,[0,"**a** "],1]');
});

test('it always makes the new text, and never cuts an emoji in two', () => {
  const roll = dice(8);
  const parts = ['a', 'b', ' ', '\n', '\u{1F44D}', '\u{1F44E}', '<', '>', 'word'];
  const text = () => Array.from({ length: roll(24) }, () => parts[roll(parts.length)] ?? '').join('');
  for (let i = 0; i < 3000; i++) {
    const [old, now] = [text(), text()];
    const change = between(old, now);
    assert.equal(change.apply(Text.of(old.split('\n'))).toString(), now);
    change.iterChanges((_a, _b, _c, _d, put) => assert.ok(!/\p{Surrogate}/u.test(put.toString()), JSON.stringify([old, now])));
  }
});
