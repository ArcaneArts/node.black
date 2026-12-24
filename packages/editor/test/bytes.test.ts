import assert from 'node:assert/strict';
import { test } from 'node:test';
import { history, undo } from '@codemirror/commands';
import { EditorState } from '@codemirror/state';
import { open, save } from '../src/bytes.ts';
import { keepEnds, oddEndsOf } from '../src/ends.ts';
import { dice } from './dice.ts';

const same = (bytes: Uint8Array) => {
  const { text, ...kept } = open(bytes);
  assert.deepEqual(save(text, kept), bytes);
  return { text, ...kept };
};
const utf8 = (text: string) => new TextEncoder().encode(text);

test('every kind of file comes out as it went in', () => {
  assert.equal(same(utf8('a\nb')).lineEnd, '\n');
  assert.equal(same(utf8('a\r\nb\r\nc\n')).lineEnd, '\r\n');
  assert.equal(same(utf8('a\rb\r')).lineEnd, '\r');
  assert.equal(same(utf8('\uFEFFa\n')).marked, true);
  assert.equal(same(Uint8Array.of(0xff, 0xfe, 0x61, 0, 0x0d, 0, 0x0a, 0)).encoding, 'utf-16le');
  assert.equal(same(Uint8Array.of(0xfe, 0xff, 0, 0x61)).encoding, 'utf-16be');
  assert.equal(same(Uint8Array.of(0x63, 0x61, 0x66, 0xe9)).text, 'café');
  same(new Uint8Array());
  same(utf8('a\0b\n\n\n'));
});

test('three thousand files of random bytes come out as they went in', () => {
  const roll = dice(3);
  for (let round = 0; round < 3000; round++) {
    const bytes = Uint8Array.from({ length: roll(40) }, () => (roll(3) === 0 ? [10, 13, 0xef, 0xbb, 0xbf, 0xff, 0xfe][roll(7)] ?? 0 : roll(256)));
    same(bytes);
  }
});

test('an old encoding is given up only when a new letter needs it', () => {
  const { text, ...kept } = open(Uint8Array.of(0xe9));
  assert.deepEqual(save(`${text}x`, kept), Uint8Array.of(0xe9, 0x78));
  assert.deepEqual(save(`${text}😀`, kept), utf8('é😀'));
});

test('odd line ends move with the text, and undo brings them back', () => {
  const { text, ...kept } = open(utf8('one\r\ntwo\r\nthree\nfour\r\n'));
  let state = EditorState.create({ doc: text, extensions: [history(), keepEnds(kept.odd)] });
  const out = () => new TextDecoder().decode(save(state.doc.toString(), { ...kept, odd: oddEndsOf(state) }));
  state = state.update({ changes: { from: 0, insert: 'zero\n' } }).state;
  assert.equal(out(), 'zero\r\none\r\ntwo\r\nthree\nfour\r\n');
  state = state.update({ changes: { from: 10, to: 20 } }).state;
  assert.ok(!/[^\r]\n/.test(out()));
  undo({ state, dispatch: (tr) => { state = tr.state; } });
  undo({ state, dispatch: (tr) => { state = tr.state; } });
  assert.equal(out(), 'one\r\ntwo\r\nthree\nfour\r\n');
});
