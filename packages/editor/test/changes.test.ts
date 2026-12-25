import assert from 'node:assert/strict';
import { test } from 'node:test';
import { EditorState } from '@codemirror/state';
import { asPage, changesOf } from '../src/markdown/changes.ts';

/** The page with [new] and {gone} words in it. */
function shown(was: string, now: string): string {
  const { marks, cells } = changesOf(was, asPage(now));
  const puts: { at: number; text: string; rank: number }[] = [];
  for (const one = marks.iter(); one.value; one.next()) {
    const { widget, block, class: name } = one.value.spec as { widget?: { text: string }; block?: boolean; class?: string };
    if (widget) puts.push({ at: one.from, text: block ? `{${widget.text}}|` : `{${widget.text}}`, rank: 1 });
    else if (name === 'ed-new') puts.push({ at: one.from, text: '[', rank: 2 }, { at: one.to, text: ']', rank: 0 });
  }
  let out = '';
  let last = 0;
  for (const { at, text } of puts.sort((a, b) => a.at - b.at || a.rank - b.rank)) {
    out += now.slice(last, at) + text;
    last = at;
  }
  return out + now.slice(last) + cells.map(({ row, column, gone, isNew }) => ` (${row},${column}: ${gone}${isNew ? ' new' : ''})`).join('');
}

test('whole words are new or gone, as somebody reads them', () => {
  assert.equal(shown('It costs 210 today.', 'It costs 230 today.'), 'It costs {210}[230] today.');
  assert.equal(shown('The **big** boat.', 'The boat.'), 'The {big }boat.');
  assert.equal(shown('One line.', 'One long line.'), 'One [long ]line.');
  assert.equal(shown('Same.', 'Same.'), 'Same.');
});

test('a new look is a change, and a mark nobody sees is not', () => {
  assert.equal(shown('It is calm now.', 'It is **calm** now.'), 'It is **[calm]** now.');
  assert.equal(shown('It is *calm* now.', 'It is _calm_ now.').replaceAll(/[[\]]/g, ''), 'It is _calm_ now.');
  assert.equal(shown('* one\n* two', '- one\n- two'), '- one\n- two');
  assert.equal(shown('- [ ] Ask\n- [ ] Print', '- [x] Ask\n- [ ] Print'), '- [x] [Ask]\n- [ ] Print');
  assert.equal(shown('# Title\n\nWords', '## Title\n\nWords'), '## [Title]\n\nWords');
});

test('lines, items and headings that are gone stand where they were', () => {
  assert.equal(shown('# One\n\nTwo.\n\nThree.', '# One\n\nThree.'), '# One\n\n{Two.}|Three.');
  assert.equal(shown('- a one\n- b two\n- c three', '- a one\n- c three'), '- a one\n{b two}|- c three');
  assert.equal(shown('One.\n\nTwo.', 'One.'), 'One.{Two.}|');
  assert.equal(shown('Old words here.', 'Something else entirely.'), '{Old words here}[Something else entirely].');
});

test('in a table it says which cell', () => {
  const table = (price: string) => `| Boat | Price |\n| --- | --- |\n| Raft | ${price} |`;
  assert.equal(shown(table('210'), table('230')), `${table('230')} (1,1: 210 new)`);
  assert.equal(shown(table('210'), table('')), `${table('')} (1,1: 210)`);
});

test('it never fails, whatever the texts are', async () => {
  const { dice } = await import('./dice.ts');
  const roll = dice(5);
  const parts = ['# ', '- ', '1. ', '> ', '**', '*', '`', '[a](b)', '| a | b |', '|---|---|', '\n', '\n\n', 'wind ', 'boat ', '\u{1F44D}', '```\n', '- [ ] ', '---\n'];
  const text = () => Array.from({ length: roll(18) }, () => parts[roll(parts.length)] ?? '').join('');
  for (let i = 0; i < 1500; i++) {
    const [was, now] = [text(), text()];
    const { marks } = changesOf(was, asPage(now));
    for (const one = marks.iter(); one.value; one.next()) assert.ok(one.to <= now.length, JSON.stringify([was, now]));
    assert.ok(EditorState.create({ doc: now }).doc.length === now.length);
  }
});
