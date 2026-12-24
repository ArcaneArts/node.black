import assert from 'node:assert/strict';
import { test } from 'node:test';
import type { EditorState, TransactionSpec } from '@codemirror/state';
import { enter, softBreak, toggleCodeBlock, toggleList, toggleLook } from '../src/markdown/blocks.ts';
import { linksIn, mentionsIn, outline } from '../src/markdown/outline.ts';
import { Page } from './page.ts';

const message = (marked: string) => new Page(marked, true);
const after = (marked: string, command: (state: EditorState) => TransactionSpec | null) => {
  const page = message(marked);
  return page.do(command(page.state)).marked;
};
const back = (marked: string, times = 1) => message(marked).back(times).marked;

test('a new line is one new line', () => {
  assert.equal(after('a|', enter), 'a\n|');
  assert.equal(after('a|b', enter), 'a\n|b');
  assert.equal(after('a\n|', enter), 'a\n\n|');
  assert.equal(after('a\n|b', enter), 'a\n\n|b');
  assert.equal(after('a|\nb', enter), 'a\n|\nb');
  assert.equal(after('**a|b**', enter), '**a**\n**|b**');
  assert.equal(after('**a|**', enter), '**a**\n|');
  assert.equal(after('- a|', enter), '- a\n- |');
  assert.equal(after('- a|', softBreak), '- a\n  |');
  assert.equal(after('- a\n- |', enter), '- a\n\n|');
  assert.equal(after('> a|', enter), '> a\n> |');
  assert.equal(after('> a\n> |', enter), '> a\n\n|');
  assert.equal(message('|').type('one\ntwo\n\nfour').text, 'one\ntwo\n\nfour');
});

test('Backspace and Delete take one line break at a time', () => {
  assert.equal(back('a\n|b'), 'a|b');
  assert.equal(back('**a**\n**|b**'), '**a|b**');
  assert.equal(back('a\n\n|b'), 'a\n|b');
  assert.equal(back('a\n|'), 'a|');
  assert.equal(back('a\nb|\nc'), 'a\n|\nc');
  assert.equal(back('a\nb|'), 'a\n|');
  assert.equal(back('- a\n  |b'), '- a|b');
  assert.equal(message('a|\nb').delete(true).marked, 'a|b');
  assert.equal(message('a|\n\nb').delete(true).marked, 'a|\nb');
  assert.equal(back('a[[b\nc]]d'), 'a|d');
});

test('each line is edited on its own', () => {
  assert.equal(message('a\n**b|**\nc').type(' ').marked, 'a\n**b** |\nc');
  assert.equal(after('a\n[[b]]\nc', (state) => toggleLook(state, 'strong')), 'a\n**[[b]]**\nc');
  assert.equal(message('a\n|').type('- b\nc').text, 'a\n- b\n- c');
  assert.equal(after('a|', (state) => toggleList(state, 'bullet')), '- a|');
  assert.equal(after('x\n[[a\nb]]\nc', (state) => toggleList(state, 'number')), 'x\n1. [[a\n2. b]]\n\nc');
  assert.equal(after('x\n[[a\nb]]\nc', toggleCodeBlock), 'x\n```\na\nb|\n```\nc');
});

test('dashes under words are a line, and four spaces are spaces', () => {
  assert.deepEqual(outline('a\n---\nb', 'message').map((one) => one.kind), ['words', 'rule', 'words']);
  assert.deepEqual(outline('    a', 'message').map((one) => one.kind), ['words']);
  assert.deepEqual(outline('a\nb', 'message'), [{ kind: 'words', words: ['a', { kind: 'break' }, 'b'] }]);
});

test('who and what a message points at', () => {
  assert.deepEqual(mentionsIn('[@Dana](node:dana) and [@Sam](node:sam), [@Dana](node:dana), not `[@Lee](node:lee)` or [Lee](node:lee)'), ['node:dana', 'node:sam']);
  assert.deepEqual(linksIn('see **[the plan](node:p1)**\n- ![a card](node:c2)\n- https://a.b/c'), [
    { address: 'node:p1', words: 'the plan' }, { address: 'node:c2', words: 'a card' }, { address: 'https://a.b/c', words: 'https://a.b/c' },
  ]);
  assert.deepEqual(linksIn('[x](javascript:alert(1))'), [{ address: '', words: 'x' }]);
});
