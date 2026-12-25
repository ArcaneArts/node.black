// What is different between two texts, put where a person would say it is. The
// server takes the same steps in crates/nbk-live/src/change.rs, and
// crates/nbk-live/tests/cases.json holds cases for both.

import { ChangeSet } from '@codemirror/state';

/** Letters of the old text, and those of the new one that stand there now. */
interface Hunk {
  from: number;
  to: number;
  start: number;
  end: number;
}

const WORD = /[\p{Alphabetic}\p{N}]/u;
const SPACE = /\p{White_Space}/u;
const isWord = (char: string) => WORD.test(char);
const isSpace = (char: string) => SPACE.test(char);

/** The letter that ends here, and the one that begins here. */
const charBefore = (text: string, at: number) => (isHalf(text, at - 1) ? text.slice(at - 2, at) : text.charAt(at - 1));
const charAt = (text: string, at: number) => String.fromCodePoint(text.codePointAt(at) ?? 0);

/** Whether this place is in the middle of an emoji. */
const isHalf = (text: string, at: number) => at > 0 && at < text.length && /[\uDC00-\uDFFF]/.test(text.charAt(at)) && /[\uD800-\uDBFF]/.test(text.charAt(at - 1));

/** Whether what two differences have between them is there by chance: a few
 * signs, with no word and no space. */
const chance = (text: string) => text.length < 8 && [...text].length < 4 && ![...text].some((char) => isWord(char) || isSpace(char));

/** Whether this is more than one word. */
const many = (text: string) => (text.match(/[\p{Alphabetic}\p{N}]+/gu)?.length ?? 0) > 1;

/** How good a place between two letters is to put something. */
function edge(text: string, at: number): number {
  // Half of an emoji is no place at all.
  if (isHalf(text, at)) return -99;
  if (at === 0 || at === text.length || text.charAt(at - 1) === '\n') return 6;
  const before = charBefore(text, at);
  const after = charAt(text, at);
  if (isSpace(before) || isSpace(after)) return 4;
  if (isWord(before) && isWord(after)) return 0;
  return /[<([{*_`"]/.test(before) || /[>)\]}*_`"]/.test(after) ? 1 : 2;
}

/** How far to move something that was put in or taken out, when the letters
 * beside it are the same as its own: "a <b> <c>" is "a " and "<b> ", and not
 * "a <" and "b> <". */
function slide(text: string, start: number, end: number, left: number, right: number): number {
  const far = 400;
  let back = 0;
  while (back < Math.min(left, far) && text[start - 1 - back] === text[end - 1 - back]) back++;
  let on = 0;
  while (on < Math.min(right, far) && text[start + on] === text[end + on]) on++;
  let best = 0;
  let most = Number.NEGATIVE_INFINITY;
  for (let by = -back; by <= on; by++) {
    const good = edge(text, start + by) + edge(text, end + by);
    if (good >= most) [best, most] = [by, good];
  }
  return best;
}

/** Leaves out the letters at both ends that are the same, and never half of an
 * emoji. */
function trim(old: string, now: string, one: Hunk): void {
  while (one.from < one.to && one.start < one.end && old[one.from] === now[one.start]) [one.from, one.start] = [one.from + 1, one.start + 1];
  if (isHalf(old, one.from) || isHalf(now, one.start)) [one.from, one.start] = [one.from - 1, one.start - 1];
  while (one.from < one.to && one.start < one.end && old[one.to - 1] === now[one.end - 1]) [one.to, one.end] = [one.to - 1, one.end - 1];
  if (isHalf(old, one.to) || isHalf(now, one.end)) [one.to, one.end] = [one.to + 1, one.end + 1];
}

/** How many signs belong to a word at most. */
const SIGNS = 4;

/** Moves both ends to the best place among the signs beside them. A passage that
 * ends in ">" before and after says nothing about that ">", and what somebody
 * else wrote behind it must not end up in front of it. */
function widen(old: string, now: string, one: Hunk, before: number, after: number): Hunk {
  const best = (chars: readonly string[], from: number, by: 1 | -1) => {
    let [far, at] = [0, 0];
    let most = edge(now, from);
    for (const char of chars.slice(0, SIGNS)) {
      if (isWord(char) || isSpace(char)) break;
      at += char.length;
      const good = edge(now, from + by * at);
      // Behind a passage the furthest of the best ones, and before it the nearest.
      if (good > most || (good === most && by === 1)) [far, most] = [at, good];
    }
    return far;
  };
  const last = best([...old.slice(one.to, Math.min(after, one.to + 2 * SIGNS))], one.end, 1);
  const first = best([...old.slice(Math.max(before, one.from - 2 * SIGNS), one.from)].reverse(), one.start, -1);
  return { from: one.from - first, to: one.to + last, start: one.start - first, end: one.end + last };
}

const lines = (text: string) => text.match(/[^\n]*\n|[^\n]+$/g) ?? [];
const words = (text: string) => text.match(/[\p{Alphabetic}\p{N}]+|[^\p{Alphabetic}\p{N}]/gu) ?? [];

/** The most steps to look for what two lists have in common. Two texts that have
 * almost nothing in common are replaced as a whole. */
const STEPS = 2000;

/** The longest list both have in common, as pairs of places (Myers). */
function common(a: readonly string[], b: readonly string[]): [number, number][] {
  let start = 0;
  while (start < Math.min(a.length, b.length) && a[start] === b[start]) start++;
  let end = 0;
  while (end < Math.min(a.length, b.length) - start && a[a.length - 1 - end] === b[b.length - 1 - end]) end++;
  const out: [number, number][] = [];
  for (let i = 0; i < start; i++) out.push([i, i]);
  // Numbers are quicker to compare than words.
  const known = new Map<string, number>();
  const numbers = (all: readonly string[]) => Int32Array.from(all.slice(start, all.length - end), (piece) => {
    const number = known.get(piece) ?? known.size;
    known.set(piece, number);
    return number;
  });
  for (const [i, j] of middle(numbers(a), numbers(b))) out.push([i + start, j + start]);
  for (let i = end; i > 0; i--) out.push([a.length - i, b.length - i]);
  return out;
}

function middle(a: Int32Array, b: Int32Array): [number, number][] {
  if (a.length === 0 || b.length === 0) return [];
  const most = Math.min(a.length + b.length, STEPS);
  const offset = most + 1;
  const far = new Int32Array(2 * most + 3);
  const trace: Int32Array[] = [];
  for (let d = 0; d <= most; d++) {
    // Only this much of it is looked at on the way back.
    trace.push(far.slice(offset - d - 1, offset + d + 2));
    for (let at = offset - d; at <= offset + d; at += 2) {
      const [under, over] = [far[at - 1] ?? 0, far[at + 1] ?? 0];
      let x = at === offset - d || (at !== offset + d && under < over) ? over : under + 1;
      while (x < a.length && x + offset - at < b.length && a[x] === b[x + offset - at]) x++;
      far[at] = x;
      if (x >= a.length && x + offset >= at + b.length) return walkBack(trace, a.length, b.length);
    }
  }
  return [];
}

function walkBack(trace: readonly Int32Array[], toX: number, toY: number): [number, number][] {
  const out: [number, number][] = [];
  let [x, y] = [toX, toY];
  for (let d = trace.length - 1; d >= 0; d--) {
    const far = (diagonal: number) => trace[d]?.[diagonal + d + 1] ?? 0;
    const at = x - y;
    const down = at === -d || (at !== d && far(at - 1) < far(at + 1));
    const before = down ? at + 1 : at - 1;
    const [fromX, fromY] = d === 0 ? [0, 0] : [far(before), far(before) - before];
    while (x > fromX && y > fromY) out.push([--x, --y]);
    [x, y] = [fromX, fromY];
  }
  return out.reverse();
}

/** How many letters make a word or a line worth finding first. */
const LONG = 4;

const letters = (text: string) => text.match(/[\p{Alphabetic}\p{N}]/gu)?.length ?? 0;

/** Where two stretches differ, when both are cut into pieces. Only pieces with at
 * least this many letters can be the same. */
function gaps(old: string, now: string, { from, to, start, end }: Hunk, cut: (text: string) => string[], least: number): Hunk[] {
  const [xs, ys] = [cut(old.slice(from, to)), cut(now.slice(start, end))];
  const places = (pieces: readonly string[], first: number) => {
    const all = [first];
    for (const piece of pieces) all.push((all.at(-1) ?? first) + piece.length);
    return all;
  };
  const counting = (pieces: readonly string[]) => [...pieces.keys()].filter((i) => letters(pieces[i] ?? '') >= least);
  const [atX, atY] = [counting(xs), counting(ys)];
  const [x, y] = [places(xs, from), places(ys, start)];
  const out: Hunk[] = [];
  let [i, j] = [from, start];
  const add = (m: number, n: number) => {
    const one: Hunk = { from: i, to: x[m] ?? to, start: j, end: y[n] ?? end };
    if (one.from < one.to || one.start < one.end) out.push(one);
    [i, j] = [x[m + 1] ?? to, y[n + 1] ?? end];
  };
  for (const [m, n] of common(atX.map((one) => xs[one] ?? ''), atY.map((one) => ys[one] ?? ''))) add(atX[m] ?? 0, atY[n] ?? 0);
  add(xs.length, ys.length);
  return out;
}

/** First the lines and then the words that both have, long ones before short
 * ones, because those mean something. Empty lines and signs are the same
 * everywhere, so they only count between words that belong together. */
function hunks(old: string, now: string): Hunk[] {
  let all = gaps(old, now, { from: 0, to: old.length, start: 0, end: now.length }, lines, LONG);
  for (const least of [LONG, 1, 0]) all = all.flatMap((gap) => gaps(old, now, gap, words, least));
  const out: Hunk[] = [];
  for (const next of all) {
    const last = out.at(-1);
    // A bracket that both texts happen to have says nothing.
    if (last && chance(old.slice(last.to, next.from))) [last.to, last.end] = [next.to, next.end];
    else out.push(next);
  }
  out.forEach((one, i) => {
    const before = out[i - 1]?.to ?? 0;
    const after = out[i + 1]?.from ?? old.length;
    if (one.from < one.to && one.start < one.end) {
      if (many(old.slice(one.from, one.to)) || many(now.slice(one.start, one.end))) {
        out[i] = widen(old, now, one, before, after);
        return;
      }
      trim(old, now, one);
    }
    const [left, right] = [one.from - before, after - one.to];
    const by = one.from === one.to ? slide(now, one.start, one.end, left, right) : one.start === one.end ? slide(old, one.from, one.to, left, right) : 0;
    out[i] = { from: one.from + by, to: one.to + by, start: one.start + by, end: one.end + by };
  });
  return out;
}

/** The smallest change we find that makes one text out of another. */
export function between(old: string, now: string): ChangeSet {
  return ChangeSet.of(hunks(old, now).map(({ from, to, start, end }) => ({ from, to, insert: now.slice(start, end) })), old.length, '\n');
}
