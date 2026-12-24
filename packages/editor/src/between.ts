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

/** Whether what two differences have between them is there by chance: a few
 * signs, with no word and no space. */
const chance = (text: string) => text.length < 4 && !/[\p{L}\p{N}\s]/u.test(text);

/** Leaves out the letters at both ends that are the same, and never half of an
 * emoji. */
function trim(old: string, now: string, one: Hunk): void {
  while (one.from < one.to && one.start < one.end && old[one.from] === now[one.start]) [one.from, one.start] = [one.from + 1, one.start + 1];
  while (one.from < one.to && one.start < one.end && old[one.to - 1] === now[one.end - 1]) [one.to, one.end] = [one.to - 1, one.end - 1];
  if (isHalf(old, one.from) || isHalf(now, one.start)) [one.from, one.start] = [one.from - 1, one.start - 1];
  if (isHalf(old, one.to) || isHalf(now, one.end)) [one.to, one.end] = [one.to + 1, one.end + 1];
}

export function between(old: string, now: string): ChangeSet {
  const all: Hunk[] = [];
  for (const { fromA, toA, fromB, toB } of presentableDiff(old, now, { scanLimit: 1000, timeout: 500 })) {
    const before = all.at(-1);
    if (before && chance(old.slice(before.to, fromA))) [before.to, before.end] = [toA, toB];
    else all.push({ from: fromA, to: toA, start: fromB, end: toB });
  }
  for (const one of all) trim(old, now, one);
  all.forEach((one, i) => {
    const left = one.from - (all[i - 1]?.to ?? 0);
    const right = (all[i + 1]?.from ?? old.length) - one.to;
    const by = one.from === one.to ? slide(now, one.start, one.end, left, right) : one.start === one.end ? slide(old, one.from, one.to, left, right) : 0;
    all[i] = { from: one.from + by, to: one.to + by, start: one.start + by, end: one.end + by };
  });
  return ChangeSet.of(all.map(({ from, to, start, end }) => ({ from, to, insert: now.slice(start, end) })), old.length, '\n');
}
