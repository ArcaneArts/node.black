// Random deletions and letters in one paragraph.

import assert from 'node:assert/strict';
import { test } from 'node:test';
import { edit, read, shown } from '../src/markdown/inline.ts';
import { dice } from './dice.ts';

const none = () => false;
/** What someone sees, with the looks named. */
const looks = (text: string) => read(text, none).map((atom) => `${atom.show}${atom.wraps.map((wrap) => wrap.format).sort().join('')}`);

const WORDS = ['a', 'Bo', ' ', ' ', '. ', '"', 'é', '👍', '*', '_', '`', '**', '**b c**', '*d*', '_e f_', '`g*`', '~~h~~', '[i **j**](/k)', '![l](m)', '\\*', '&amp;', '<kbd>n</kbd>', '[^1]', '\n', '  \n', '[', ']', '<', '***o* p**', '(q)'];

/** A third of ten thousand. */
export const anyWords = (part: number) => test(`3334 random deletions and letters do what they look like, part ${part}`, () => {
  const roll = dice(part * 7);
  let gaveUp = 0;
  for (let round = 0; round < 3334; round++) {
    const flat = Array.from({ length: 1 + roll(9) }, () => WORDS[roll(WORDS.length)] ?? '').join('').trim();
    if (/\n\s*\n/.test(flat)) continue;
    const atoms = read(flat, none);
    if (atoms.length === 0) continue;
    const first = roll(atoms.length);
    const last = Math.min(atoms.length - 1, first + roll(4));
    const a = atoms[first];
    const b = atoms[last];
    if (!a || !b) continue;
    const insert = roll(2) === 0 ? '' : 'z';
    const { text } = edit(flat, { from: a.at, to: b.at + b.src.length, insert, typed: false }, none);
    const wanted = shown(atoms.slice(0, first)) + insert + shown(atoms.slice(last + 1));
    // Nobody sees how many spaces there are before a line break.
    const seen = (words: string) => words.replace(/\s+/g, ' ').trim();
    assert.equal(seen(shown(read(text, none))), seen(wanted), `${JSON.stringify(flat)} without ${first} to ${last} became ${JSON.stringify(text)}`);
    // Every word keeps its look, unless Markdown has no way to say it.
    if (/ \n/.test(flat)) continue;
    const before = looks(flat);
    const after = looks(text);
    const same = [...before.slice(0, first), ...before.slice(last + 1)].every((look, i) => look === after[i < first ? i : i + insert.length] || /^[\s\p{P}\p{S}]/u.test(look));
    if (!same) {
      gaveUp += 1;
      if (process.env['SHOW']) console.log(`${JSON.stringify(flat)} without ${first} to ${last}: ${JSON.stringify(text)}`);
    }
  }
  assert.ok(gaveUp < 25, `${gaveUp} of 3334 lost a look on a letter`);
});
