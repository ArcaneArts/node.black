// From bytes to what stands on the screen: lines, the ones that belong
// together, and the ones that are the same.

import { between, endsTrace, goesOn, type Level, levelIn, type Said, type When, whenIn } from './said.ts';

export interface Line {
  /** Where it is in the file, in bytes, and where the next one starts. */
  at: number;
  end: number;
  /** Without the signs that color it in a terminal, and cut if it is very long. */
  text: string;
  /** Not all of it is in `text`. */
  cut: boolean;
  when: When | undefined;
  said: Said | undefined;
  /** It goes on with the line before, such as a step of a stack trace. */
  goes: boolean;
}

/** Longer lines are cut, until somebody wants the rest. */
export const SHOWN = 4000;
const COLORS = /\x1b\[[0-?]*[ -/]*[@-~]/g;
const ODD = /[\x00-\x08\x0b-\x1f\x7f]/g;
const reader = new TextDecoder();

/** What a line says, the way it is shown: each sign takes the room of one letter,
 * so it is known beforehand where a line wraps. */
export function plain(text: string): string {
  let out = text.endsWith('\r') ? text.slice(0, -1) : text;
  if (out.includes('\x1b')) out = out.replace(COLORS, '');
  if (out.includes('\t')) {
    let long = 0;
    out = out.split('\t').map((part, i, all) => {
      long += part.length;
      const room = i === all.length - 1 ? 0 : 4 - (long % 4);
      long += room;
      return part + ' '.repeat(room);
    }).join('');
  }
  return out.replace(ODD, '·');
}

/** One line from its bytes, with or without its end. `shown` is how many letters of
 * it to show. */
export function lineOf(all: Uint8Array, at: number, end: number, year: number, shown = SHOWN): Line {
  const bytes = all.at(-1) === 10 ? all.subarray(0, -1) : all;
  const cut = bytes.length > shown * 4;
  const whole = plain(reader.decode(cut ? bytes.subarray(0, shown * 4) : bytes));
  const text = whole.slice(0, shown);
  const goes = goesOn(text);
  const when = goes ? undefined : whenIn(text, year);
  return { at, end, text, cut: cut || whole.length > shown, when, said: goes ? undefined : levelIn(text, when?.to), goes };
}

/** Whole lines from bytes that begin at `at`. The last one may have no end. */
export function linesIn(bytes: Uint8Array, at: number, year: number): Line[] {
  const out: Line[] = [];
  for (let from = 0; from < bytes.length;) {
    const next = bytes.indexOf(10, from);
    const end = next < 0 ? bytes.length : next + 1;
    out.push(lineOf(bytes.subarray(from, next < 0 ? end : next), at + from, at + end, year));
    from = end;
  }
  return out;
}

/** Several that are the same. */
export interface Fold {
  times: number;
  /** The first line of the first one, and of the last. */
  first: Line;
  last: Line;
  /** Where the last one ends. */
  end: number;
  open: boolean;
}

/** What is drawn in one row. */
export interface Row {
  line: Line;
  /** How bad it is, also for the lines that go on with one. */
  level: Level | undefined;
  /** On the first row of several that are the same. */
  fold: Fold | undefined;
  /** How long after the one before, in milliseconds. */
  after: number | undefined;
}

/** Whether two lines are the same but for the time they were written. Only a time
 * that stands where logs have it is left out, and every other letter counts. */
function same(a: Line, b: Line): boolean {
  if (a.cut || b.cut) return false;
  if (!a.when || !b.when) return a.text === b.text;
  return a.when.from === b.when.from && a.text.slice(a.when.to) === b.text.slice(b.when.to) && a.text.slice(0, a.when.from) === b.text.slice(0, b.when.from);
}

/** Nobody has a stack trace as long as this. */
const LONGEST = 2000;

/** A line with everything that goes on with it: `lines[from]` up to `lines[to]`. */
interface Whole { from: number; to: number }

function together(lines: readonly Line[]): Whole[] {
  const out: Whole[] = [];
  let trace = false;
  lines.forEach((line, i) => {
    const last = out.at(-1);
    const goes = last !== undefined && i - last.from < LONGEST && (line.goes || (trace && !line.when && endsTrace(line.text)));
    if (goes) last.to = i + 1;
    else out.push({ from: i, to: i + 1 });
    trace = goes && line.goes;
  });
  return out;
}

export function rowsOf(lines: readonly Line[], isOpen: (from: number, to: number) => boolean = () => false): Row[] {
  const all = together(lines);
  const alike = (a: Whole, b: Whole): boolean => {
    if (a.to - a.from !== b.to - b.from || lines[a.from]?.text.trim() === '') return false;
    for (let i = 0; i < a.to - a.from; i++) {
      const [one, other] = [lines[a.from + i], lines[b.from + i]];
      if (!one || !other || !same(one, other)) return false;
    }
    return true;
  };
  const out: Row[] = [];
  let before: When | undefined;
  const draw = ({ from, to }: Whole, fold: Fold | undefined) => {
    const head = lines[from];
    for (let i = from; i < to; i++) {
      const line = lines[i];
      if (line) out.push({ line, level: head?.said?.level, fold: i === from ? fold : undefined, after: between(before, line.when) });
    }
    before = head?.when ?? before;
  };
  for (let at = 0; at < all.length;) {
    let next = at + 1;
    for (let [a, b] = [all[at], all[next]]; a && b && alike(a, b); [a, b] = [b, all[next]]) next += 1;
    const [one, last] = [all[at], all[next - 1]];
    const [first, latest, end] = [lines[one?.from ?? 0], lines[last?.from ?? 0], lines[(last?.to ?? 1) - 1]?.end ?? 0];
    if (!one || !first || !latest) break;
    const fold = next - at > 1 ? { times: next - at, first, last: latest, end, open: isOpen(first.at, end) } : undefined;
    draw(one, fold);
    if (!fold || fold.open) for (const more of all.slice(at + 1, next)) draw(more, undefined);
    before = latest.when ?? before;
    at = next;
  }
  return out;
}

/** Letters that are as wide as two. */
const WIDE = /[\u1100-\u115f\u2e80-\ua4cf\uac00-\ud7a3\uf900-\ufaff\ufe30-\ufe6f\uff00-\uff60\uffe0-\uffe6]|[\u{1f000}-\u{1faff}]/gu;
export const widthOf = (text: string): number => (/^[\x20-\x7e]*$/.test(text) ? text.length : text.length + (text.match(WIDE)?.filter((one) => one.length === 1).length ?? 0));
