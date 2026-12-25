// Changes to a rich text file. Each one is as small as it can be, and whatever it
// does not touch stays as another program wrote it.

import { type Align, type Look, type Rich, read, THING } from './read.ts';

/** A piece of the file, and what comes in its place. In order, none in another. */
export interface Put {
  from: number;
  to: number;
  insert: string;
}

/** What a toolbar can change about letters. */
export type Wanted = Partial<Pick<Look, 'bold' | 'italic' | 'under' | 'strike' | 'size' | 'color'>>;

/** Whether the file ends here in a word that letters behind it would become a
 * part of, such as `\b` before `c`. */
function openWord(before: string): boolean {
  const word = /(\\+)(?:[a-zA-Z]+)(?:-?\d+)?$/.exec(before);
  return word !== null && (word[1]?.length ?? 0) % 2 === 1;
}

/** Puts all of it into the file. */
export function apply(source: string, puts: readonly Put[]): string {
  let out = '';
  let at = 0;
  const add = (piece: string) => {
    if (piece === '') return;
    if (/^[a-zA-Z0-9 -]/.test(piece) && openWord(out.slice(-40))) out += ' ';
    out += piece;
  };
  for (const { from, to, insert } of puts) {
    // What was there is only looked at where something is cut.
    if (at === 0 && out === '') out = source.slice(0, from);
    else add(source.slice(at, from));
    add(insert);
    at = to;
  }
  if (puts.length === 0) return source;
  add(source.slice(at));
  return out;
}

/** Text as the file has it. `instead` is how many letters stand in for one that
 * not every program knows. */
export function encode(text: string, instead: number): string {
  let out = '';
  for (let i = 0; i < text.length; i++) {
    const code = text.charCodeAt(i);
    const char = text.charAt(i);
    if (char === '\n') out += '\\par\n';
    else if (char === '\t') out += '\\tab ';
    else if (char === '\u2028') out += '\\line ';
    else if (char === '\u00a0') out += '\\~';
    else if (char === '\\' || char === '{' || char === '}') out += `\\${char}`;
    else if (char === THING) out += '';
    else if (code >= 32 && code < 127) out += char;
    else if (code >= 127) {
      const number = code > 32767 ? code - 65536 : code;
      out += instead === 0 ? `\\u${number} ` : instead === 1 ? `\\u${number}?` : `{\\uc1\\u${number}?}`;
    }
  }
  return out;
}

const WORDS: { [Name in keyof Wanted]-?: (value: NonNullable<Wanted[Name]> | null) => string } = {
  bold: (on) => (on ? '\\b' : '\\b0'),
  italic: (on) => (on ? '\\i' : '\\i0'),
  under: (on) => (on ? '\\ul' : '\\ulnone'),
  strike: (on) => (on ? '\\strike' : '\\strike0'),
  size: (size) => `\\fs${size ?? 24}`,
  // The caller puts the number of a color in its place.
  color: (color) => `\\cf${color ?? 0}`,
};
const NAMES: Readonly<Record<string, keyof Wanted>> = { b: 'bold', i: 'italic', ul: 'under', ulnone: 'under', strike: 'strike', fs: 'size', cf: 'color' };

/** The file with a color in its list, and the number of that color. */
function withColor(rich: Rich, color: string | null): { puts: Put[]; number: number } {
  if (color === null) return { puts: [], number: 0 };
  const known = rich.colors.indexOf(color);
  if (known >= 0) return { puts: [], number: known };
  const part = (at: number) => Number.parseInt(color.slice(at, at + 2), 16);
  const entry = `\\red${part(1)}\\green${part(3)}\\blue${part(5)};`;
  if (rich.colorsEnd > 0) return { puts: [{ from: rich.colorsEnd - 1, to: rich.colorsEnd - 1, insert: entry }], number: rich.colors.length };
  const at = rich.head > 0 ? rich.head : (/^\{\\rtf\d*(?:\\(?:ansi|ansicpg|mac|pca?|deff|deflang|uc)\d*)*(?: |(?=[\\{}\r\n]))/.exec(rich.source)?.[0].length ?? 6);
  return { puts: [{ from: at, to: at, insert: `{\\colortbl;${entry}}` }], number: 1 };
}

/** The words for some looks, such as `\b\fs28`. */
const wordsFor = (wanted: Wanted, color: number): string => (Object.keys(wanted) as (keyof Wanted)[])
  .map((name) => (name === 'color' ? `\\cf${color}` : (WORDS[name] as (value: unknown) => string)(wanted[name]))).join('');

/** Where new text goes, and how letters are written there. */
function placeAt(rich: Rich, at: number): { at: number; instead: number } {
  const { from, to, text, things, linkEnd } = rich;
  const left = at - 1;
  // It goes on like the letter before it, in the same paragraph.
  if (left >= 0 && text.charCodeAt(left) !== 10 && !(things.has(left) && things.get(left)?.is === 'cell')) {
    const out = linkEnd[left] ?? 0;
    // Behind a link it is not a part of the link.
    if (out > 0 && (at >= text.length || (linkEnd[at] ?? 0) !== out)) return { at: out, instead: rich.instead[left] ?? 1 };
    return { at: to[left] ?? rich.end, instead: rich.instead[left] ?? 1 };
  }
  if (at < text.length) return { at: from[at] ?? rich.end, instead: rich.instead[at] ?? 1 };
  return { at: rich.end, instead: rich.instead[left] ?? 1 };
}

/** The dot that the paragraph around a place begins with. */
function dotOf(rich: Rich, at: number): string | null {
  const start = rich.text.lastIndexOf('\n', at - 1) + 1;
  return at > start && rich.things.get(start)?.is === 'dot' ? rich.source.slice(rich.from[start], rich.to[start]) : null;
}

/** Text as it will be seen once it is there: in a list, each new paragraph begins
 * with a dot too. */
export function typed(rich: Rich, at: number, text: string): string {
  const plain = text.replaceAll(THING, '');
  return dotOf(rich, at) === null ? plain : plain.replaceAll('\n', `\n${THING}`);
}

/** The same for the file. A dot is like the one before it, or the next number. */
function written(rich: Rich, at: number, text: string, instead: number): string {
  let dot = dotOf(rich, at) ?? '';
  return text.split(`\n${THING}`).map((piece, i) => {
    if (i === 0) return encode(piece, instead);
    dot = dot.replace(/(\D)(\d+)(?=[.)][^{}]*\}$)/, (_, before: string, number: string) => before + String(Number(number) + 1));
    return `\\par\n${dot}${encode(piece, instead)}`;
  }).join('');
}

/** What a change to the visible text does in the file. What is put in has been
 * through `typed`. `looks` are for text after somebody chose, say, bold. */
export function change(rich: Rich, edits: readonly { from: number; to: number; insert: string }[], looks: Wanted | null = null): Put[] {
  const puts: Put[] = [];
  let table: Put[] = [];
  for (const { from, to, insert: text } of edits) {
    const cuts: Put[] = [];
    for (let i = from; i < to; i++) {
      const [start, end] = [rich.from[i] ?? 0, rich.to[i] ?? 0];
      const last = cuts.at(-1);
      // Two letters can come from one place in the file.
      if (last && last.to >= start) last.to = Math.max(last.to, end);
      else cuts.push({ from: start, to: end, insert: '' });
    }
    if (text !== '') {
      const place = placeAt(rich, from);
      let words = written(rich, from, text, place.instead);
      if (looks && Object.keys(looks).length > 0) {
        const color = withColor(rich, looks.color ?? null);
        table = color.puts;
        words = `{${wordsFor(looks, color.number)} ${words}}`;
      }
      const same = cuts.find((cut) => cut.from <= place.at && place.at <= cut.to);
      if (same) same.insert = words;
      else cuts.push({ from: place.at, to: place.at, insert: words });
    }
    puts.push(...cuts);
  }
  return [...table, ...puts].sort((a, b) => a.from - b.from || a.to - b.to);
}

/** Letters that stand side by side in the file. */
function runs(rich: Rich, from: number, to: number): [from: number, to: number][] {
  const out: [number, number][] = [];
  for (let i = from; i < to; i++) {
    if (rich.text.charCodeAt(i) === 10 || rich.things.has(i)) continue;
    const [start, end] = [rich.from[i] ?? 0, rich.to[i] ?? 0];
    const last = out.at(-1);
    if (last && (last[1] >= start || /^[\r\n]+$/.test(rich.source.slice(last[1], start)))) last[1] = Math.max(last[1], end);
    else out.push([start, end]);
  }
  return out;
}

/** Changes how letters look. */
export function dress(rich: Rich, from: number, to: number, wanted: Wanted): Put[] {
  const { source } = rich;
  const color = withColor(rich, wanted.color ?? null);
  const puts: Put[] = [...color.puts];
  for (const [start, end] of runs(rich, from, to)) {
    // A group that is only these letters gets another word, and no group in it.
    const own = source[end] === '}' ? /\{((?:\\(?:b|i|ul|ulnone|strike|fs|cf)\d*)+) $/.exec(source.slice(Math.max(0, start - 120), start)) : null;
    if (own) {
      const words = new Map([...(own[1] ?? '').matchAll(/\\([a-z]+)\d*/g)].map(([word, name = '']) => [NAMES[name], word] as const));
      for (const name of Object.keys(wanted) as (keyof Wanted)[]) words.set(name, wordsFor({ [name]: wanted[name] }, color.number));
      puts.push({ from: start - own[0].length, to: start, insert: `{${[...words.values()].join('')} ` });
    } else puts.push({ from: start, to: start, insert: `{${wordsFor(wanted, color.number)} ` }, { from: end, to: end, insert: '}' });
  }
  return puts.sort((a, b) => a.from - b.from || a.to - b.to);
}

const ALIGN: Readonly<Record<Align, string>> = { left: '\\ql', center: '\\qc', right: '\\qr', justify: '\\qj' };

/** The paragraph a letter is in, counted from 0. */
export function lineAt(rich: Rich, at: number): number {
  let line = 0;
  for (let i = rich.text.indexOf('\n'); i >= 0 && i < at; i = rich.text.indexOf('\n', i + 1)) line += 1;
  return line;
}

/** Where a paragraph begins and ends in the visible text. */
function bounds(text: string, line: number): [from: number, to: number] {
  let from = 0;
  for (let i = 0; i < line; i++) from = text.indexOf('\n', from) + 1;
  const to = text.indexOf('\n', from);
  return [from, to < 0 ? text.length : to];
}

/** Puts a word for one paragraph where programs look for it. That is not the same
 * place in every file, so each one is tried and looked at. */
function align1(source: string, line: number, to: Align): string {
  const rich = read(source);
  if (rich.lines[line]?.align === to) return source;
  const [from, end] = bounds(rich.text, line);
  const places = [
    from > 0 ? rich.to[from - 1] : undefined,
    from < rich.text.length ? rich.from[from] : rich.end,
    end < rich.text.length ? rich.from[end] : rich.end,
  ];
  let best = source;
  for (const at of places) {
    if (at === undefined) continue;
    const old = /\\q[lcrj] ?$/.exec(source.slice(Math.max(0, at - 5), at));
    const made = apply(source, [{ from: at - (old?.[0].length ?? 0), to: at, insert: `${ALIGN[to]} ` }]);
    const now = read(made);
    if (now.text !== rich.text || now.lines[line]?.align !== to) continue;
    best = made;
    // It must not reach back to the one before.
    if (line === 0 || now.lines[line - 1]?.align === rich.lines[line - 1]?.align) return made;
  }
  return best;
}

/** The file with some paragraphs aligned, and the ones around them as they were. */
export function align(rich: Rich, first: number, last: number, to: Align): string {
  let { source } = rich;
  for (let line = last; line >= first; line--) source = align1(source, line, to);
  // What was said about one paragraph goes on for the ones after it, until
  // something else is said, or a group ends.
  for (let tries = 0; tries < 20; tries++) {
    const now = read(source).lines;
    const other = rich.lines.findIndex((one, line) => (line < first || line > last) && now[line]?.align !== one.align);
    if (other < 0) break;
    const back = align1(source, other, rich.lines[other]?.align ?? 'left');
    if (back === source) break;
    source = back;
  }
  return source;
}

/** The one stretch in which two files differ. */
export function difference(before: string, after: string): Put {
  const most = Math.min(before.length, after.length);
  let from = 0;
  while (from < most && before.charCodeAt(from) === after.charCodeAt(from)) from += 1;
  let end = 0;
  while (end < most - from && before.charCodeAt(before.length - 1 - end) === after.charCodeAt(after.length - 1 - end)) end += 1;
  return { from, to: before.length - end, insert: after.slice(from, after.length - end) };
}

/** An empty file, as every program reads it. */
export const EMPTY = '{\\rtf1\\ansi\\ansicpg1252\\deff0{\\fonttbl{\\f0\\fswiss\\fcharset0 Helvetica;}}{\\colortbl;}\n\\pard\\f0\\fs24 }';
