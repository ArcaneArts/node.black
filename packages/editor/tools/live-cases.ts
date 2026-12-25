// Writes what the browser makes of a few hundred random changes and texts, for the
// Rust side to compare itself with.
//   node tools/live-cases.ts > ../../crates/nbk-live/tests/cases.json

import { ChangeSet, Text } from '@codemirror/state';
import { between } from '../src/between.ts';
import { dice } from '../test/dice.ts';

const roll = dice(2026);
const LETTERS = ['a', 'b', ' ', '\n', 'é', '👍', 'x', 'yz', ''];
const words = (most: number) => Array.from({ length: roll(most) }, () => LETTERS[roll(LETTERS.length)] ?? '').join('');

/** Places between whole letters. */
const places = (text: string) => {
  const out = [0];
  for (const char of text) out.push((out.at(-1) ?? 0) + char.length);
  return out;
};

function change(text: string): ChangeSet {
  const all = places(text);
  let set = ChangeSet.empty(text.length);
  const many = 1 + roll(3);
  const cuts = Array.from({ length: many * 2 }, () => all[roll(all.length)] ?? 0).sort((a, b) => a - b);
  const parts = Array.from({ length: many }, (_, i) => ({ from: cuts[i * 2] ?? 0, to: roll(3) === 0 ? (cuts[i * 2] ?? 0) : (cuts[i * 2 + 1] ?? 0), insert: Text.of(words(4).split('\n')) }));
  set = ChangeSet.of(parts, text.length, '\n');
  return set;
}

const changes = Array.from({ length: 400 }, () => {
  const text = words(16);
  const doc = Text.of(text.split('\n'));
  const a = change(text);
  const b = change(text);
  const at = places(text)[roll(places(text).length)] ?? 0;
  return {
    text,
    a: a.toJSON(),
    b: b.toJSON(),
    after: a.apply(doc).toString(),
    over: a.map(b).toJSON(),
    first: a.map(b, true).toJSON(),
    at,
    before: a.mapPos(at, -1),
    behind: a.mapPos(at, 1),
  };
});
const PIECES = ['wind', 'boat', 'the', 'a', 'é', '👍', ' ', ' ', '\n', '. ', '<', '>', '**', '(', ')', '- '];
const some = (most: number) => Array.from({ length: roll(most) }, () => PIECES[roll(PIECES.length)] ?? '');
/** The same text after somebody worked on it, or after a long time. */
function later(pieces: readonly string[]): string[] {
  const out = [...pieces];
  for (let i = roll(roll(4) === 0 ? 20 : 4); i >= 0; i--) out.splice(roll(out.length + 1), roll(3) === 0 ? roll(6) : 0, ...some(5));
  return out;
}
const texts = Array.from({ length: 400 }, () => {
  const pieces = some(60);
  const [old, now] = [pieces.join(''), later(pieces).join('')];
  return { old, now, change: between(old, now).toJSON() };
});
const list = (all: readonly unknown[]) => `[\n${all.map((one) => JSON.stringify(one)).join(',\n')}\n]`;
console.log(`{"changes":${list(changes)},\n"texts":${list(texts)}}`);
