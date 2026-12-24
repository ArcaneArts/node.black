// Real files, written by many people in many ways: every Markdown file in this
// repository and in the packages it uses, and every CommonMark example. Opening
// and saving one changes nothing. Changing a word changes that word. Three files
// run a third of them each, side by side.

import assert from 'node:assert/strict';
import { globSync, readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { test } from 'node:test';
import { EditorState, Text } from '@codemirror/state';
import { open, save } from '../src/bytes.ts';
import { keepEnds, oddEndsOf } from '../src/ends.ts';
import { markdownLanguage } from '../src/markdown/grammar.ts';
import { names } from '../src/markdown/lines.ts';
import { draw } from '../src/markdown/marks.ts';
import { settled } from '../src/markdown/settle.ts';
import { structure } from '../src/markdown/structure.ts';
import { dice } from './dice.ts';

const PARTS = 3;

const root = new URL('../../../', import.meta.url).pathname;
const language = markdownLanguage([]);
const spec = readFileSync(createRequire(import.meta.url).resolve('commonmark-spec/spec.txt'), 'utf8');
const files: { name: string; bytes: Uint8Array }[] = [
  ...globSync(['*.md', 'docs/*.md', 'packages/*/*.md', 'drafts/*.md', 'node_modules/.pnpm/*/node_modules/*/*.md', 'node_modules/.pnpm/*/node_modules/@*/*/*.md'], { cwd: root }).map((name) => ({ name, bytes: new Uint8Array(readFileSync(root + name)) })),
  ...[...spec.matchAll(/^`{32} example\n([^]*?)^\.\n/gm)].map((found, i) => ({ name: `example ${i + 1}`, bytes: new TextEncoder().encode((found[1] ?? '').replaceAll('→', '\t')) })),
].filter(({ bytes }) => bytes.length < 60_000);

const opened = (bytes: Uint8Array) => {
  const { text, odd, ...kept } = open(bytes);
  const state = EditorState.create({ doc: Text.of(text.split('\n')), extensions: [EditorState.lineSeparator.of('\n'), keepEnds(odd), language, names, settled, structure({ breaks: false })] });
  return { state, saved: (now: EditorState) => save(now.doc.toString(), { ...kept, odd: oddEndsOf(now) }) };
};

export function anyFiles(part: number): void {
  const mine = files.filter((_, i) => i % PARTS === part - 1);

  test(`${mine.length} of ${files.length} files come out as they went in`, () => {
    assert.ok(files.length > 700, `only ${files.length} files`);
    for (const { name, bytes } of mine) {
      const { state, saved } = opened(bytes);
      draw(state, [{ from: 0, to: state.doc.length }]);
      assert.deepEqual(saved(state), bytes, name);
    }
  });

  test('a new word is the only thing that is new', () => {
    const roll = dice(4 + part);
    let changed = 0;
    for (const { name, bytes } of mine) {
      const { state, saved } = opened(bytes);
      const text = state.doc.toString();
      // Words on their own, away from marks, addresses and code.
      const words = [...text.matchAll(/(?<=[a-z] )[a-z]{2,}(?= [a-z])/g)];
      for (let i = 0; i < 2 && words.length > 0; i++) {
        const word = words[roll(words.length)];
        if (!word) continue;
        const to = word.index + word[0].length;
        const next = state.update({ changes: { from: word.index, to, insert: 'boathouse' }, userEvent: 'input.replace' }).state;
        assert.equal(next.doc.toString(), `${text.slice(0, word.index)}boathouse${text.slice(to)}`, name);
        const back = next.update({ changes: { from: word.index, to: word.index + 9, insert: word[0] }, userEvent: 'input.replace' }).state;
        assert.deepEqual(saved(back), bytes, name);
        changed += 1;
      }
    }
    assert.ok(changed > 60, `only ${changed} words`);
  });
}
