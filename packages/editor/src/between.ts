// What is different between two texts, put where a person would say it is. The
// server does the same in crates/nbk-live/src/change.rs.

import { presentableDiff } from '@codemirror/merge';
import { ChangeSet } from '@codemirror/state';

interface Hunk {
  from: number;
  to: number;
  start: number;
  end: number;
}

const WORD = /[\p{L}\p{N}]/u;

/** How good a place between two letters is to put something. */
function edge(text: string, at: number): number {
  const before = text.charAt(at - 1);
  const after = text.charAt(at);
  if (!before || before === '\n' || !after) return 6;
  if (/\s/.test(before) || /\s/.test(after)) return 4;
  if (WORD.test(before) && WORD.test(after)) return 0;
  // Half of an emoji is no place at all.
  if (/[\uDC00-\uDFFF]/.test(after)) return -9;
  return /[<([{*_`"]/.test(before) || /[>)\]}*_`"]/.test(after) ? 1 : 2;
}

/** How far to move something that was put in or taken out, when the letters
 * beside it are the same as its own. */
function slide(text: string, start: number, end: number, left: number, right: number): number {
  const far = 400;
  let back = 0;
  while (back < Math.min(left, far) && text[start - 1 - back] === text[end - 1 - back]) back++;
  let on = 0;
  while (on < Math.min(right, far) && text[start + on] === text[end + on]) on++;
  let best = 0;
  let most = -99;
  for (let by = -back; by <= on; by++) {
    const good = edge(text, start + by) + edge(text, end + by);
    if (good >= most) [best, most] = [by, good];
  }
  return best;
}

const isHalf = (text: string, at: number) => at > 0 && at < text.length && /[\uDC00-\uDFFF]/.test(text.charAt(at)) && /[\uD800-\uDBFF]/.test(text.charAt(at - 1));

export function between(old: string, now: string): ChangeSet {
  const all = presentableDiff(old, now, { scanLimit: 1000, timeout: 500 }).map(({ fromA, toA, fromB, toB }): Hunk => {
    const first = isHalf(old, fromA) || isHalf(now, fromB) ? 1 : 0;
    const last = isHalf(old, toA) || isHalf(now, toB) ? 1 : 0;
    return { from: fromA - first, to: toA + last, start: fromB - first, end: toB + last };
  });
  all.forEach((one, i) => {
    const left = one.from - (all[i - 1]?.to ?? 0);
    const right = (all[i + 1]?.from ?? old.length) - one.to;
    const by = one.from === one.to ? slide(now, one.start, one.end, left, right) : one.start === one.end ? slide(old, one.from, one.to, left, right) : 0;
    all[i] = { from: one.from + by, to: one.to + by, start: one.start + by, end: one.end + by };
  });
  return ChangeSet.of(all.map(({ from, to, start, end }) => ({ from, to, insert: now.slice(start, end) })), old.length, '\n');
}
