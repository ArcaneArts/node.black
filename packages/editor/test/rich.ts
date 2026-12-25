// Edits a rich text file at random, and looks after every step whether the file
// says exactly what it should, and whether everything around the edit is as it
// was. Used by the tests, and by tools/rich-files.ts for real files.
import assert from 'node:assert/strict';
import { align, apply, change, dress, lineAt, typed, type Wanted } from '../src/rich/edit.ts';
import { type Align, type Look, type Rich, read } from '../src/rich/read.ts';
import { dice } from './dice.ts';

const PIECES = ['a', 'and so on', ' ', '\u00fcber', '\n', 'one\ntwo', '\u20ac 5', '\\ {b} \\par', '\ud83d\ude00', '\t', '-1', '7', '\u6f22\u5b57', '  x '];

/** Everything about the letters somebody did not touch. */
const lookOf = (rich: Rich, at: number): Look | undefined => rich.looks[rich.look[at] ?? 0];
/** Cells and rows belong to a table, and nothing here takes them out. */
const isFixed = (rich: Rich, at: number): boolean => ['cell', 'row'].includes(rich.things.get(at)?.is ?? '');

/** Braces that belong together, outside of pictures and the like. */
function depth(source: string): number {
  let now = 0;
  for (let at = 0; at < source.length; at++) {
    const bin = source[at] === '\\' ? /^\\bin(\d+) ?/.exec(source.slice(at, at + 20)) : null;
    if (bin) at += bin[0].length + Number(bin[1]) - 1;
    else if (source[at] === '\\') at += 1;
    else if (source[at] === '{') now += 1;
    else if (source[at] === '}') now -= 1;
  }
  return now;
}

export function disturb(source: string, seed: number, steps: number): string {
  const roll = dice(seed);
  let rich = read(source);
  const braces = depth(source);
  for (let step = 0; step < steps; step++) {
    const { text } = rich;
    let [from, to] = [roll(text.length + 1), 0];
    // Never half of an emoji, as in any editor.
    const whole = (at: number) => (at > 0 && at < text.length && /[\udc00-\udfff]/.test(text[at] ?? '') && /[\ud800-\udbff]/.test(text[at - 1] ?? '') ? at - 1 : at);
    from = whole(from);
    to = whole(Math.min(text.length, from + (roll(3) === 0 ? roll(40) : roll(4))));
    if (to < from) to = from;
    for (let at = from; at < to; at++) if (isFixed(rich, at)) { to = at; break; }
    const what = roll(10);
    const about = `seed ${seed}, step ${step}, ${what} at ${from}-${to} of ${JSON.stringify(text.slice(Math.max(0, from - 12), to + 12))}`;
    let next: Rich;
    if (what < 7) {
      const insert = what < 5 ? typed(rich, from, PIECES[roll(PIECES.length)] ?? '') : '';
      const looks: Wanted | null = what === 4 ? { bold: true, color: '#aa0033' } : null;
      const puts = change(rich, [{ from, to, insert }], insert ? looks : null);
      next = read(apply(rich.source, puts));
      assert.equal(next.text, text.slice(0, from) + insert + text.slice(to), about);
      for (let at = 0; at < from; at++) assert.deepEqual(lookOf(next, at), lookOf(rich, at), `${about}: letter ${at} before it looks different`);
      const by = next.text.length - text.length;
      for (let at = to; at < text.length; at++) assert.deepEqual(lookOf(next, at + by), lookOf(rich, at), `${about}: letter ${at} after it looks different`);
      if (looks && insert) assert.deepEqual([lookOf(next, from)?.bold, lookOf(next, from)?.color], [true, '#aa0033'], about);
      else if (insert && from > 0 && text[from - 1] !== '\n' && !lookOf(rich, from - 1)?.link && !rich.things.has(from - 1)) assert.deepEqual(lookOf(next, from), lookOf(rich, from - 1), `${about}: it does not go on like the letter before`);
    } else if (what < 9) {
      const all: Wanted[] = [{ bold: true }, { bold: false }, { italic: true }, { under: true }, { under: false }, { size: 36 }, { color: '#1155cc' }, { color: null }, { strike: true, italic: false }];
      const wanted = all[roll(all.length)] ?? {};
      next = read(apply(rich.source, dress(rich, from, to, wanted)));
      assert.equal(next.text, text, about);
      for (let at = 0; at < text.length; at++) {
        const inside = at >= from && at < to && text[at] !== '\n' && !rich.things.has(at);
        const looks = lookOf(rich, at);
        if (inside || (text[at] !== '\n' && !rich.things.has(at))) assert.deepEqual(lookOf(next, at), inside && looks ? { ...looks, ...wanted } : looks, `${about}: ${JSON.stringify(wanted)}, letter ${at}`);
      }
    } else {
      const to1 = (['left', 'center', 'right', 'justify'] as Align[])[roll(4)] ?? 'left';
      const [first, last] = [lineAt(rich, from), lineAt(rich, to)];
      next = read(align(rich, first, last, to1));
      assert.equal(next.text, text, about);
      assert.deepEqual(next.lines.map((one) => one.align), rich.lines.map((one, at) => (at >= first && at <= last ? to1 : one.align)), `${about}: ${to1} for ${first}-${last}`);
    }
    assert.equal(depth(next.source), braces, `${about}: the braces`);
    rich = next;
  }
  return rich.source;
}
