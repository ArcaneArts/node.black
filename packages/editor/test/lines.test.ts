import assert from 'node:assert/strict';
import { test } from 'node:test';
import { EditorState } from '@codemirror/state';
import { markdownLanguage } from '../src/markdown/language.ts';
import { describe, flatAt, isEmptyParagraph, isOpen } from '../src/markdown/lines.ts';

const language = markdownLanguage([]);
const stateOf = (doc: string) => EditorState.create({ doc, extensions: [language] });

/** Each line as "kind start-text", with what it is in. */
const lines = (text: string) => {
  const state = stateOf(text);
  return Array.from({ length: state.doc.lines }, (_, i) => {
    const info = describe(state, state.doc.line(i + 1));
    const kind = info.kind === 'blank' && isEmptyParagraph(state, info) ? 'empty' : info.kind;
    return `${'>'.repeat(info.quotes)}${info.items.map((item) => (item.starts ? '*' : '.')).join('')}${kind}:${state.doc.sliceString(info.start, info.line.to)}`;
  });
};

test('every line knows what it is and where its words begin', () => {
  assert.deepEqual(lines('# Hi ##\n\ntext\nmore\n\nTitle\n==='), ['heading:Hi ##', 'blank:', 'words:text', 'words:more', 'blank:', 'heading:Title', 'under:===']);
  assert.deepEqual(lines('- a\n  b\n  - [x] c\n\n    d\n\n10. e'), ['*words:a', '.words:b', '.*words:c', '..blank:', '..words:d', 'blank:', '*words:e']);
  assert.deepEqual(lines('> a\nlazy\n>\n> - b\n>   c'), ['>words:a', 'words:lazy', '>blank:', '>*words:b', '>.words:c']);
  assert.deepEqual(lines('```js\n  a\n\n```\n\n    b\n\n    c'), ['fence:```js', 'code:  a', 'code:', 'fence:```', 'blank:', 'code:b', 'code:', 'code:c']);
  assert.deepEqual(lines('- ```\n  a\n    b\n  ```'), ['*fence:```', '.code:a', '.code:  b', '.fence:```']);
  assert.deepEqual(lines('|a|\n|-|\n|b|\n\n***\n\n<div>\n\n[x]: /y'), ['table:|a|', 'table:|-|', 'table:|b|', 'blank:', 'rule:***', 'blank:', 'raw:<div>', 'blank:', 'raw:[x]: /y']);
  assert.deepEqual(lines('---\na: 1\n---\n\ntext'), ['front:---', 'front:a: 1', 'front:---', 'blank:', 'words:text']);
  assert.deepEqual(lines('- \n- a'), ['*words:', '*words:a']);
  assert.deepEqual(lines('[^1]: note\n    more\n\ntext'), ['words:note', 'words:more', 'blank:', 'words:text']);
});

test('two rules are not front matter', () => {
  assert.deepEqual(lines('---\n\ntext\n\n---'), ['rule:---', 'blank:', 'words:text', 'blank:', 'rule:---']);
});

test('every second blank line is an empty paragraph', () => {
  assert.deepEqual(lines(''), ['empty:']);
  assert.deepEqual(lines('a\n\nb'), ['words:a', 'blank:', 'words:b']);
  assert.deepEqual(lines('a\n\n\n\nb'), ['words:a', 'blank:', 'empty:', 'blank:', 'words:b']);
  assert.deepEqual(lines('a\n\n'), ['words:a', 'blank:', 'empty:']);
  assert.deepEqual(lines('a\n'), ['words:a', 'blank:']);
  assert.deepEqual(lines('\n\na'), ['empty:', 'blank:', 'words:a']);
  assert.deepEqual(lines('\na'), ['blank:', 'words:a']);
  assert.deepEqual(lines('> '), ['>empty:']);
  assert.deepEqual(lines('> a\n>\n> '), ['>words:a', '>blank:', '>empty:']);
  assert.deepEqual(lines('a\n\n\nb'), ['words:a', 'blank:', 'blank:', 'words:b']);
});

test('hidden lines are not open', () => {
  const state = stateOf('a\n\n```\nb\n```\n\n---\n\nT\n---');
  const open = Array.from({ length: state.doc.lines }, (_, i) => isOpen(state, describe(state, state.doc.line(i + 1))));
  assert.deepEqual(open, [true, false, false, true, false, false, false, false, true, false]);
});

test('a paragraph is one text, whatever its lines start with', () => {
  const of = (text: string, line: number) => {
    const state = stateOf(text);
    return flatAt(state, describe(state, state.doc.line(line)))?.text;
  };
  assert.equal(of('> - a **b\n>   c** d\ne', 2), 'a **b\nc** d\ne');
  assert.equal(of('## a b ##', 1), 'a b');
  assert.equal(of('a\nb\n---', 1), 'a\nb');
  assert.equal(of('- [ ] a', 1), 'a');
  assert.equal(of('```\na\n```', 2), undefined);
});
