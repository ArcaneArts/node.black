import assert from 'node:assert/strict';
import { test } from 'node:test';
import type { EditorState, TransactionSpec } from '@codemirror/state';
import { enter, indent, insertBlock, insertMarkdown, linkAlone, linkAt, setHeading, setLink, softBreak, toggleCodeBlock, toggleList, toggleLook, toggleQuote } from '../src/markdown/blocks.ts';
import { Page } from './page.ts';

const after = (marked: string, command: (state: EditorState) => TransactionSpec | null) => {
  const page = new Page(marked);
  return page.do(command(page.state)).marked;
};
const typed = (marked: string, text: string) => new Page(marked).type(text).marked;
const back = (marked: string, times = 1) => new Page(marked).back(times).marked;

test('writing a page from nothing, without knowing any Markdown', () => {
  const page = new Page('|').type('Launch brief').do(null);
  page.do(setHeading(page.state, 1)).type('\nWe open on ');
  page.do(toggleLook(page.state, 'strong')).type('14 January');
  page.do(toggleLook(page.state, 'strong')).type('.\nBring:\n');
  page.do(toggleList(page.state, 'bullet')).type('ropes\noars\n\nDone');
  assert.equal(page.text, '# Launch brief\n\nWe open on **14 January**.\n\nBring:\n\n- ropes\n- oars\n\nDone');
  assert.deepEqual(page.page, ['h1 Launch brief', 'We open on 14 January.', 'Bring:', '- ropes', '- oars', 'Done']);
});

test('writing the same page in Markdown', () => {
  const page = new Page('|').type('# Launch brief\nWe open on **14 January**.\n- ropes\noars\n\n1. one\ntwo\n\n> said\n\n- [ ] do\nmore');
  assert.equal(page.text, '# Launch brief\n\nWe open on **14 January**.\n\n- ropes\n- oars\n\n1. one\n2. two\n\n> said\n\n- [ ] do\n- [ ] more');
});

test('Enter in paragraphs', () => {
  assert.equal(after('a|', enter), 'a\n\n|');
  assert.equal(after('a|b', enter), 'a\n\n|b');
  assert.equal(after('a |b', enter), 'a\n\n|b');
  assert.equal(after('a **b|c** d', enter), 'a **b**\n\n**|c** d');
  assert.equal(after('|ab\n\nc', enter), '\n\n|ab\n\nc');
  assert.equal(after('a|\n\nb', enter), 'a\n\n|\n\nb');
  assert.equal(after('one\ntwo| three', enter), 'one\ntwo\n\n|three');
  assert.equal(after('a|- b', enter), 'a\n\n|\\- b');
  assert.equal(after('a[[b\n\nc]]d', enter), 'a\n\n|d');
});

test('Enter in headings', () => {
  assert.equal(after('# T|', enter), '# T\n\n|');
  assert.equal(after('# T| ##', enter), '# T ##\n\n|');
  assert.equal(after('T|\n===', enter), 'T\n===\n\n|');
  assert.equal(after('## a|b', enter), '## a\n\n## |b');
  assert.equal(after('# |T', enter), '\n\n# |T');
});

test('Enter in lists', () => {
  assert.equal(after('- a|', enter), '- a\n- |');
  assert.equal(after('- a|\n- b', enter), '- a\n- |\n- b');
  assert.equal(after('- a\n- |', enter), '- a\n\n|');
  assert.equal(after('- a\n- |\n- b', enter), '- a\n\n|\n\n- b');
  assert.equal(after('- a\n  - |', enter), '- a\n- |');
  assert.equal(after('- a|\n\n- b', enter), '- a\n\n- |\n\n- b');
  assert.equal(after('- [x] a|b', enter), '- [x] a\n- [ ] |b');
  assert.equal(after('1. a|\n2. b\n3. c', enter), '1. a\n2. |\n3. b\n4. c');
  assert.equal(after('1. a|\n1. b', enter), '1. a\n1. |\n1. b');
  assert.equal(after('* a\n    * b|', enter), '* a\n    * b\n    * |');
  assert.equal(after('> - a|', enter), '> - a\n> - |');
  assert.equal(after('- |a', enter), '- \n- |a');
  assert.equal(after('9. a|\n10. b\n    - c', enter), '9. a\n10. |\n11. b\n    - c');
  assert.equal(after('8. x\n9. a|\n10. b', enter), '8. x\n9. a\n10. |\n11. b');
});

test('Enter in quotes and code', () => {
  assert.equal(after('> a|', enter), '> a\n>\n> |');
  assert.equal(after('> a\n>\n> |', enter), '> a\n\n|');
  assert.equal(after('```\n  a|\n```', enter), '```\n  a\n  |\n```');
  assert.equal(typed('|', '```js\nlet a'), '```js\nlet a|\n```');
  assert.equal(typed('a\n\n|\n\nb', '```\nx'), 'a\n\n```\nx|\n```\n\nb');
  assert.equal(typed('|', '---\na'), '---\n\na|');
  assert.equal(typed('|', '| a | b |\n'), '| a | b |\n| --- | --- |\n| |    |     |');
});

test('a new line in the same paragraph', () => {
  assert.equal(after('a|b', softBreak), 'a\\\n|b');
  assert.equal(after('- a|', softBreak), '- a\\\n  |');
  assert.equal(after('> a|', softBreak), '> a\\\n> |');
});

test('Backspace at the start of things', () => {
  assert.equal(back('a\n\n|b'), 'a|b');
  assert.equal(back('**a**\n\n**|b**'), '**a|b**');
  assert.equal(back('a\n\n|'), 'a|');
  assert.equal(back('a\n\n|\n\nb'), 'a|\n\nb');
  assert.equal(back('# |T'), '|T');
  assert.equal(back('T|\n===', 1), '|');
  assert.equal(back('- |a'), '|a');
  assert.equal(back('- a\n- |b\n- c'), '- a\n\n|b\n\n- c');
  assert.equal(back('- a\n  - |b'), '- a\n- |b');
  assert.equal(back('> |a'), '|a');
  assert.equal(back('a\n\n---\n\n|b'), 'a\n\n|b');
  assert.equal(back('# T\n\n|a\nb'), '# T|a b');
  assert.equal(back('```\n|\n```'), '|');
  assert.equal(back('- a\n\n|b'), '- a|b');
  assert.equal(back('|a'), '|a');
});

test('Backspace takes what is seen, never a mark', () => {
  assert.equal(back('**bold**|'), '**bol|**');
  assert.equal(back('**b**|'), '|');
  assert.equal(back('[a](/b)|c', 1), '|c');
  assert.equal(back('a\\*|'), 'a|');
  assert.equal(back('a👍🏽|'), 'a|');
  assert.equal(back('`ab`|', 2), '|');
  assert.equal(new Page('one **two** |').delete(false, true).marked, 'one |');
  assert.equal(new Page('|**a**b').delete(true).marked, '|b');
  assert.equal(new Page('a|\n\n**b**').delete(true).marked, 'a|**b**');
});

test('deleting from one block into another', () => {
  assert.equal(back('# On[[e\n\ntext **bo]]ld** end'), '# On|**ld** end');
  assert.equal(back('- a[[b\n- cd\n- e]]f'), '- a|f');
  assert.equal(back('a[[b\n\n## c]]d ##'), 'a|d');
  assert.equal(back('a[[b\n\nc]]d\n==='), 'a|d');
  assert.equal(back('A[[b\n===\n\nc]]d'), '# A|d');
  assert.equal(back('a[[b\n\n```\nc\nd]]e\n```'), 'a|\n\n```\ne\n```');
  assert.equal(back('```\na[[b\nc\n```\n\nd]]e'), '```\na|\n```\n\ne');
  assert.equal(back('[[# all\n\nof it]]'), '|');
  assert.equal(back('a\n\n[[b\n\n- ]]c'), 'a\n\n- |c');
  assert.equal(new Page('a[[b\n\n**c]]d**').type('x').marked, 'ax|**d**');
});

test('words that would turn into something else after a deletion stay words', () => {
  assert.equal(back('[[a]]- b'), '|\\- b');
  assert.equal(back('[[a]]# b'), '|\\# b');
  assert.equal(back('[[a]]1. b'), '|1\\. b');
});

test('Tab and Shift Tab', () => {
  const tab = (text: string) => after(text, (state) => indent(state, 1));
  const untab = (text: string) => after(text, (state) => indent(state, -1));
  assert.equal(tab('- a\n- b|'), '- a\n  - b|');
  assert.equal(tab('- a|'), '- a|');
  assert.equal(tab('1. a\n2. b|\n3. c'), '1. a\n   1. b|\n2. c');
  assert.equal(tab('1. a\n   1. b\n2. c|'), '1. a\n   1. b\n   2. c|');
  assert.equal(tab('- a\n- b|\n  - c'), '- a\n  - b|\n    - c');
  assert.equal(untab('- a\n  - b|\n  - c'), '- a\n- b|\n  - c');
  assert.equal(untab('1. a\n   1. b|\n2. c'), '1. a\n2. b|\n3. c');
  assert.equal(untab('- a|'), 'a|');
  assert.equal(tab('- a\n- [[b\n- c]]'), '- a\n  - [[b\n  - c]]');
  assert.equal(untab('* a\n\t* b|'), '* a\n* b|');
});

test('headings, lists and quotes from the toolbar', () => {
  const list = (text: string, kind: 'bullet' | 'number' | 'task') => after(text, (state) => toggleList(state, kind));
  assert.equal(after('a|', (state) => setHeading(state, 2)), '## a|');
  assert.equal(after('## a|', (state) => setHeading(state, 1)), '# a|');
  assert.equal(after('# a|', (state) => setHeading(state, 0)), 'a|');
  assert.equal(after('a|\n---', (state) => setHeading(state, 1)), '# a|');
  assert.equal(after('a|\n---\nb', (state) => setHeading(state, 0)), 'a|\n\nb');
  assert.equal(after('a|\nb', (state) => setHeading(state, 1)), '# a| b');
  assert.equal(list('a|', 'bullet'), '- a|');
  assert.equal(list('[[a\n\nb\n\nc]]', 'number'), '1. [[a\n2. b\n3. c]]');
  assert.equal(list('- a|', 'number'), '1. a|');
  assert.equal(list('- a|', 'task'), '- [ ] a|');
  assert.equal(list('- [x] a|', 'bullet'), '- a|');
  assert.equal(list('- a|', 'bullet'), 'a|');
  assert.equal(list('- [[a\n- b]]', 'bullet'), '[[a\n\nb]]');
  assert.equal(list('1. a\n   more|', 'bullet'), '- a\n  more|');
  assert.equal(after('a|\n\nb', toggleQuote), '> a|\n\nb');
  assert.equal(after('> a|', toggleQuote), 'a|');
  assert.equal(after('[[a\n\nb]]', toggleQuote), '> [[a\n>\n> b]]');
  assert.equal(after('a **b**|', toggleCodeBlock), '```\na b|\n```');
  assert.equal(after('```js\na *b*|\n```', toggleCodeBlock), '|a \\*b*');
});

test('bold and links', () => {
  const bold = (text: string) => after(text, (state) => toggleLook(state, 'strong'));
  assert.equal(bold('a [[b]]'), 'a **[[b]]**');
  assert.equal(bold('[[a\n\nb]]'), '**[[a**\n\n**b]]**');
  assert.equal(bold('**[[a]]**'), '[[a]]');
  const page = new Page('**bold|**');
  page.do(toggleLook(page.state, 'strong')).type(' x');
  assert.equal(page.marked, '**bold** x|');
  assert.equal(typed('**bold|**', ' and more'), '**bold and more|**');
  assert.equal(after('see [[this]]', (state) => setLink(state, '/a')), 'see [[[this]]](/a)');
  assert.equal(after('see [th|is](/a)', (state) => setLink(state, '/b')), 'see [th|is](/b)');
  assert.equal(after('see [th|is](/a)', (state) => setLink(state, null)), 'see th|is');
  assert.equal(linkAt(new Page('see [th|is](</a b> "t")').state)?.address, '/a b');
  const alone = (marked: string) => linkAlone(new Page(marked).state);
  assert.equal(alone('a\n\n[Ta|sks](node:t)\n\nb'), 3);
  assert.equal(alone('- [Ta|sks](node:t)'), 2);
  assert.equal(alone('see [Ta|sks](node:t)'), null);
  assert.equal(alone('[Ta|sks](node:t) [b](node:b)'), null);
  assert.equal(alone('# [Ta|sks](node:t)'), null);
  assert.equal(alone('<https://exam|ple.org>'), null);
});

test('putting blocks in', () => {
  assert.equal(after('a|\n\nb', (state) => insertBlock(state, '---')), 'a\n\n---|\n\nb');
  assert.equal(after('- |\n- b', (state) => insertBlock(state, '```\n\n```', 4)), '- ```\n  |\n  ```\n\n- b');
  assert.equal(after('> a|', (state) => insertBlock(state, 'x\ny')), '> a\n>\n> x\n> y|');
});

test('pasting Markdown', () => {
  const paste = (text: string, words: string) => after(text, (state) => insertMarkdown(state, words));
  assert.equal(paste('a |c', '**b** '), 'a **b** |c');
  assert.equal(paste('a|d', 'b\n\nc'), 'a\n\nb\n\nc|\n\nd');
  assert.equal(paste('|', '# T\n\n- a\n'), '# T\n\n- a|');
  assert.equal(paste('> |', 'a\n\nb'), '> a\n>\n> b|');
  assert.equal(paste('**a|d**', 'b\n\nc'), '**a**\n\nb\n\nc|\n\n**d**');
  assert.equal(paste('```\n|\n```', 'a\n*b*'), '```\na\n*b*|\n```');
});

test('undo takes back one thing at a time', async () => {
  const { undo } = await import('@codemirror/commands');
  const page = new Page('1. a|\n2. b');
  page.do(enter(page.state));
  undo({ state: page.state, dispatch: (tr) => { page.state = tr.state; } });
  assert.equal(page.marked, '1. a|\n2. b');
});
