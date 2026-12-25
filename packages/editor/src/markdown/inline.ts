// One paragraph, heading or table cell, seen two ways: as the Markdown in the
// file, and as what someone reads. People edit what they read. This file turns
// such an edit into Markdown that says exactly that, and leaves every character
// alone that the edit did not reach.
//
// "Flat" text is the paragraph without the "> " and indentation its lines may
// start with. See lines.ts for how it maps to places in the file.

import type { SyntaxNode } from '@lezer/common';
import { entity } from './entities.ts';
import { inlineParser } from './grammar.ts';

export type Format = 'strong' | 'em' | 'strike' | 'code' | 'link' | 'html';

/** Something around some words, such as bold. Shared by all of its words, so
 * that two bold words beside each other are one bold or two. */
export interface Wrap {
  readonly format: Format;
  readonly open: string;
  readonly close: string;
  /** Where its words are, in the flat text it was read from. */
  readonly from: number;
  readonly to: number;
}

/** One thing someone reads: a character, or something that acts like one. */
export interface Atom {
  /** `soft` is a line break in the file that reads as a space. */
  readonly kind: 'char' | 'object' | 'soft' | 'hard';
  /** What the file says. "\*" for a star. */
  readonly src: string;
  readonly show: string;
  /** From the outside in. */
  readonly wraps: readonly Wrap[];
  readonly at: number;
}

const OBJECT = '\uFFFC';
const SPACE = /^\s$/u;
const isSpace = (atom: Atom) => atom.kind === 'soft' || atom.kind === 'hard' || (atom.kind === 'char' && SPACE.test(atom.show));

export type Defined = (label: string) => boolean;
export const labelOf = (label: string) => label.trim().replace(/\s+/g, ' ').toLowerCase();

const PAIRS: Record<string, Format> = { b: 'strong', strong: 'strong', i: 'em', em: 'em', s: 'strike', del: 'strike', u: 'html', ins: 'html', kbd: 'html', sub: 'html', sup: 'html', mark: 'html', small: 'html' };

/** Everything in it, in reading order. */
export function read(flat: string, defined: Defined): Atom[] {
  const atoms: Atom[] = [];
  const chars = (from: number, to: number, wraps: readonly Wrap[]) => {
    for (let at = from; at < to;) {
      const char = String.fromCodePoint(flat.codePointAt(at) ?? 0);
      atoms.push(char === '\n' ? { kind: 'soft', src: char, show: ' ', wraps, at } : { kind: 'char', src: char, show: char, wraps, at });
      at += char.length;
    }
  };
  const object = (node: SyntaxNode, wraps: readonly Wrap[]) =>
    atoms.push({ kind: 'object', src: flat.slice(node.from, node.to), show: OBJECT, wraps, at: node.from });
  const inside = (format: Format, outer: { from: number; to: number }, from: number, to: number): Wrap =>
    ({ format, open: flat.slice(outer.from, from), close: flat.slice(to, outer.to), from, to });

  const walk = (parent: SyntaxNode, from: number, to: number, wraps: readonly Wrap[]) => {
    const inner: SyntaxNode[] = [];
    for (let node = parent.firstChild; node; node = node.nextSibling) if (node.from >= from && node.to <= to) inner.push(node);
    let at = from;
    for (let i = 0; i < inner.length; i++) {
      const node = inner[i];
      if (!node || node.from < at) continue;
      if (node.name === 'HTMLTag') {
        const pair = pairOf(flat, inner, i);
        if (pair && pair.end.from > node.to) {
          chars(at, node.from, wraps);
          const wrap = inside(pair.format, { from: node.from, to: pair.end.to }, node.to, pair.end.from);
          walk(parent, node.to, pair.end.from, [...wraps, wrap]);
          at = pair.end.to;
          continue;
        }
      }
      if (node.name.endsWith('Mark')) continue;
      chars(at, node.from, wraps);
      at = node.to;
      one(node, wraps);
    }
    chars(at, to, wraps);
  };

  const one = (node: SyntaxNode, wraps: readonly Wrap[]) => {
    const { name, from, to } = node;
    const first = node.firstChild;
    const last = node.lastChild;
    if ((name === 'StrongEmphasis' || name === 'Emphasis' || name === 'Strikethrough') && first && last) {
      const format = name === 'StrongEmphasis' ? 'strong' : name === 'Emphasis' ? 'em' : 'strike';
      return walk(node, first.to, last.from, [...wraps, inside(format, node, first.to, last.from)]);
    }
    if (name === 'InlineCode' && first && last) {
      const code = flat.slice(first.to, last.from);
      const pad = /^[ \n]/.test(code) && /[ \n]$/.test(code) && /[^ \n]/.test(code) ? 1 : 0;
      return chars(first.to + pad, last.from - pad, [...wraps, inside('code', node, first.to + pad, last.from - pad)]);
    }
    // A bare address looks like a link, though nothing marks it as one.
    if (name === 'URL') return chars(from, to, [...wraps, { format: 'link', open: '', close: '', from, to }]);
    if (name === 'Autolink' && first && last) return chars(first.to, last.from, [...wraps, inside('link', node, first.to, last.from)]);
    if (name === 'Link' && first) {
      const { end, known } = linkText(flat, node, defined);
      if (known && end === first.to) return void object(node, wraps);
      if (known) return walk(node, first.to, end, [...wraps, inside('link', node, first.to, end)]);
      // Nothing says where it goes, so these are only brackets.
      return walk(node, from, to, wraps);
    }
    if (name === 'Image') {
      if (linkText(flat, node, defined).known) return void object(node, wraps);
      return walk(node, from, to, wraps);
    }
    if (name === 'Escape') return void atoms.push({ kind: 'char', src: flat.slice(from, to), show: flat.slice(from + 1, to), wraps, at: from });
    if (name === 'Entity') {
      const show = entity(flat.slice(from, to));
      return show === null ? chars(from, to, wraps) : void atoms.push({ kind: 'char', src: flat.slice(from, to), show, wraps, at: from });
    }
    if (name === 'HardBreak' || (name === 'HTMLTag' && /^<br\s*\/?>$/i.test(flat.slice(from, to)))) {
      return void atoms.push({ kind: 'hard', src: flat.slice(from, to), show: '\n', wraps, at: from });
    }
    if (['HTMLTag', 'Comment', 'ProcessingInstruction', 'FootnoteRef', 'NamedLink'].includes(name)) return void object(node, wraps);
    chars(from, to, wraps);
  };

  const paragraph = inlineParser.parse(flat).topNode.firstChild;
  if (!paragraph) {
    chars(0, flat.length, []);
    return atoms;
  }
  // The parser leaves out spaces around a paragraph. Someone who just typed one
  // still has to see it.
  chars(0, paragraph.from, []);
  walk(paragraph, paragraph.from, paragraph.to, []);
  const last = atoms.at(-1);
  if (last?.src === '\\' && last.at + 1 === paragraph.to && flat[paragraph.to] === '\n') {
    // A line break with nothing after it yet.
    atoms[atoms.length - 1] = { ...last, kind: 'hard', src: '\\\n', show: '\n' };
    chars(paragraph.to + 1, flat.length, []);
  } else chars(paragraph.to, flat.length, []);
  return atoms;
}

/** Where the words of a link end, and whether anything says where it goes. */
export function linkText(text: string, node: SyntaxNode, defined: Defined): { end: number; known: boolean } {
  const marks = node.getChildren('LinkMark');
  const start = marks[0]?.to ?? node.from;
  const end = marks[1]?.from ?? node.to;
  if (marks.length > 2 || node.getChild('URL')?.from === end + 2) return { end, known: true };
  const label = node.getChild('LinkLabel');
  const named = label ? text.slice(label.from + 1, label.to - 1) : '';
  return { end, known: defined(labelOf(named.trim() ? named : text.slice(start, end))) };
}

function pairOf(flat: string, siblings: SyntaxNode[], start: number): { format: Format; end: SyntaxNode } | null {
  const tag = siblings[start];
  const name = tag && /^<([a-z]+)[^>]*>$/i.exec(flat.slice(tag.from, tag.to))?.[1]?.toLowerCase();
  const format = name ? PAIRS[name] : undefined;
  if (!name || !format) return null;
  let depth = 0;
  for (const node of siblings.slice(start)) {
    if (node.name !== 'HTMLTag') continue;
    const text = flat.slice(node.from, node.to).toLowerCase();
    if (new RegExp(`^<${name}[\\s>]`).test(text)) depth += 1;
    else if (new RegExp(`^</${name}\\s*>$`).test(text) && --depth === 0) return { format, end: node };
  }
  return null;
}

export const shown = (atoms: readonly Atom[]) => atoms.map((atom) => atom.show).join('');
const has = (atom: Atom | undefined, format: Format) => atom?.wraps.some((wrap) => wrap.format === format) ?? false;

/** What a new character here belongs to. */
export function wrapsAt(atoms: readonly Atom[], at: number): readonly Wrap[] {
  const before = atoms.findLast((atom) => atom.at + atom.src.length <= at);
  const after = atoms.find((atom) => atom.at >= at);
  const holds = (wrap: Wrap) => wrap.from <= at && at <= wrap.to;
  const a = before?.wraps.filter(holds) ?? [];
  const b = after?.wraps.filter(holds) ?? [];
  return a.length >= b.length ? a : b;
}

/**
 * Where the cursor belongs when it could be on either side of something hidden.
 * After bold it stays in the bold, as in any word processor. After a link it is
 * outside. Code has room for both, because its edge can be seen.
 */
export function settleCursor(atoms: readonly Atom[], at: number, length: number): number {
  const before = atoms.findLast((atom) => atom.at + atom.src.length <= at);
  const after = atoms.find((atom) => atom.at >= at);
  if (!before && !after) return Math.min(at, length);
  const code = [...(before?.wraps ?? []), ...(after?.wraps ?? [])].find((wrap) => wrap.format === 'code' && (at === wrap.from || at === wrap.to));
  if (code) return at;
  if (before) {
    let to = before.at + before.src.length;
    const within = after?.wraps ?? [];
    // Leaving a link or code means leaving whatever is inside it as well.
    const left = before.wraps.filter((wrap) => !within.includes(wrap));
    const first = left.findIndex((wrap) => wrap.format === 'link' || wrap.format === 'code');
    if (first >= 0) for (const wrap of left.slice(first)) to += wrap.close.length;
    return to;
  }
  const first = after?.wraps.findIndex((wrap) => wrap.format === 'link' || wrap.format === 'code') ?? -1;
  const start = after?.at ?? 0;
  if (!after || first < 0) return start;
  return start - after.wraps.slice(first).reduce((sum, wrap) => sum + wrap.open.length, 0);
}

export interface Written {
  text: string;
  /** Where each atom starts in the text. */
  at: number[];
}

/** Puts the marks around the words. Reading and writing changes nothing. */
export function write(atoms: readonly Atom[]): Written {
  let text = '';
  const at: number[] = [];
  let open: Wrap[] = [];
  for (let i = 0; i <= atoms.length; i++) {
    const wraps = atoms[i]?.wraps ?? [];
    const keep = open.findIndex((wrap) => !wraps.includes(wrap));
    const stay = keep < 0 ? open : open.slice(0, keep);
    for (const wrap of open.slice(stay.length).reverse()) text += wrap.close;
    const next = inOrder(atoms, i, wraps.filter((wrap) => !stay.includes(wrap)));
    for (const wrap of next) text += wrap.open;
    open = [...stay, ...next];
    const atom = atoms[i];
    if (!atom) break;
    at.push(text.length);
    text += atom.src;
  }
  return { text, at };
}

const MARKS: Record<'strong' | 'em' | 'strike' | 'code', string> = { strong: '**', em: '*', strike: '~~', code: '`' };
export const wrapFor = (format: keyof typeof MARKS): Wrap => ({ format, open: MARKS[format], close: MARKS[format], from: -1, to: -1 });
export const linkTo = (address: string): Wrap => ({ format: 'link', open: '[', close: `](${addressText(address)})`, from: -1, to: -1 });

/** An address the way Markdown needs it written. */
export function addressText(address: string): string {
  const clean = address.trim().replace(/[\n\r]/g, '');
  return /[\s()<>]/.test(clean) ? `<${clean.replace(/[<>]/g, (c) => encodeURIComponent(c))}>` : clean;
}

const TRIMMED: readonly Format[] = ['strong', 'em', 'strike'];

/** Bold cannot start or end with a space in Markdown. Nobody can see that it
 * does not, so the space simply is not bold. */
function trimmed(atoms: readonly Atom[]): Atom[] {
  const out = [...atoms];
  for (let i = 0; i < out.length; i++) {
    for (const wrap of out[i]?.wraps ?? []) {
      if (!TRIMMED.includes(wrap.format) || wrap.open.startsWith('<')) continue;
      const start = i === 0 || !out[i - 1]?.wraps.includes(wrap);
      if (!start) continue;
      let end = i;
      while (out[end + 1]?.wraps.includes(wrap)) end++;
      const without = (at: number) => {
        const atom = out[at];
        if (atom) out[at] = { ...atom, wraps: atom.wraps.filter((one) => one !== wrap) };
      };
      let from = i;
      while (from <= end && isSpace(out[from] ?? never())) without(from++);
      while (end >= from && isSpace(out[end] ?? never())) without(end--);
    }
  }
  return out;
}

function never(): never {
  throw new Error('looked past the end');
}

/** Bold that ends in the middle of italics cuts the italics in two, because marks
 * cannot cross. Each part is its own from here on. */
function untangled(atoms: readonly Atom[]): Atom[] {
  const out: Atom[] = [];
  let open: Wrap[] = [];
  const now = new Map<Wrap, Wrap>();
  atoms.forEach((atom, i) => {
    const keep = open.findIndex((wrap) => !atom.wraps.includes(wrap));
    const stay = keep < 0 ? open : open.slice(0, keep);
    for (const wrap of open.slice(stay.length)) if (atom.wraps.includes(wrap)) now.set(wrap, { ...(now.get(wrap) ?? wrap) });
    open = [...stay, ...inOrder(atoms, i, atom.wraps.filter((wrap) => !stay.includes(wrap)))];
    out.push(now.size === 0 ? atom : { ...atom, wraps: atom.wraps.map((wrap) => now.get(wrap) ?? wrap) });
  });
  return out;
}

/** Marks that start at the same place, the one that reaches furthest first. */
function inOrder(atoms: readonly Atom[], from: number, wraps: Wrap[]): Wrap[] {
  if (wraps.length < 2) return wraps;
  const reach = (wrap: Wrap) => {
    if (wrap.format === 'code') return -1;
    let i = from;
    while (atoms[i]?.wraps.includes(wrap)) i++;
    return i;
  };
  const far = new Map(wraps.map((wrap) => [wrap, reach(wrap)]));
  return [...wraps].sort((a, b) => (far.get(b) ?? 0) - (far.get(a) ?? 0) || wraps.indexOf(a) - wraps.indexOf(b));
}

/** "_" only works at the edge of a word. */
function starred(atoms: Atom[]): Atom[] {
  const fresh = new Map<Wrap, Wrap>();
  const letter = (atom: Atom | undefined) => atom?.kind === 'char' && /^[\p{L}\p{N}]$/u.test(atom.show);
  atoms.forEach((atom, i) => {
    for (const wrap of atom.wraps) {
      if (!wrap.open.startsWith('_') || fresh.has(wrap)) continue;
      // Another mark in between makes it the edge of a word.
      const touches = (other: Atom | undefined) => letter(other) && other?.wraps.every((one) => atom.wraps.includes(one)) && atom.wraps.every((one) => one === wrap || other.wraps.includes(one));
      const [before, after] = [atoms[i - 1], atoms[i + 1]];
      if ((!before?.wraps.includes(wrap) && touches(before)) || (!after?.wraps.includes(wrap) && touches(after))) {
        const stars = '*'.repeat(wrap.open.length);
        fresh.set(wrap, { ...wrap, open: stars, close: stars });
      }
    }
  });
  return fresh.size === 0 ? atoms : atoms.map((atom) => ({ ...atom, wraps: atom.wraps.map((wrap) => fresh.get(wrap) ?? wrap) }));
}

/** Two spaces before a line break would make it a hard one, and an empty line
 * would end the paragraph. They are kept in the list with nothing to write, so
 * that places in it stay the same. */
function noSpacesBeforeBreaks(all: Atom[]): Atom[] {
  let broken = true;
  const atoms = all.map((atom) => {
    const empty = broken && atom.kind === 'soft' && !has(atom, 'code');
    const bare = broken && atom.kind === 'hard' && atom.src.startsWith(' ');
    if (atom.kind !== 'char' || atom.show !== ' ') broken = atom.kind === 'soft' || atom.kind === 'hard';
    return empty ? { ...atom, src: '', show: '' } : bare ? { ...atom, src: '\\\n' } : atom;
  });
  return atoms.map((atom, i) => (atom.src === ' ' && atoms[i + 1]?.src === ' ' && !has(atom, 'code') && atoms.slice(i + 1).find((one) => one.src !== ' ')?.kind === 'soft' ? { ...atom, src: '', show: '' } : atom));
}

/** Two bold pieces that just met become one. */
function joined(atoms: readonly Atom[], seam: number): Atom[] {
  const before = atoms[seam - 1];
  const after = atoms[seam];
  if (!before || !after) return [...atoms];
  let out = [...atoms];
  for (const wrap of after.wraps) {
    const other = before.wraps.find((one) => one.format === wrap.format && one !== wrap);
    if (!other || before.wraps.includes(wrap)) continue;
    if ((wrap.format === 'link' || wrap.format === 'html') && (wrap.open !== other.open || wrap.close !== other.close)) continue;
    out = out.map((atom, i) => (i >= seam && atom.wraps.includes(wrap) ? { ...atom, wraps: atom.wraps.map((one) => (one === wrap ? other : one)) } : atom));
  }
  return out;
}

const isWritten = (wrap: Wrap) => wrap.open !== '';
const formatsOf = (atom: Atom) => [...new Set(atom.wraps.filter(isWritten).map((wrap) => wrap.format))].sort().join(' ');

/** Whether reading it back gives the same words with the same looks. */
function reads(atoms: readonly Atom[], written: Written, defined: Defined): { ok: true } | { ok: false; at: number; found: Atom[] } {
  const found = read(written.text, defined);
  let next = 0;
  const wrong = atoms.findIndex((atom) => {
    if (atom.src === '') return false;
    const other = found[next++];
    return !other || other.show !== atom.show || other.kind !== atom.kind || formatsOf(other) !== formatsOf(atom);
  });
  if (wrong < 0 && found.length === next) return { ok: true };
  return { ok: false, at: wrong < 0 ? atoms.length : wrong, found };
}

const SPECIAL = /^[\\`*_{}[\]<>()#+\-.!|~&:/@]$/;
const PUNCTUATION = /^[\p{P}\p{S}]$/u;

/** Writes these words with these looks, changing marks where Markdown needs
 * other ones. Gives up a look before it shows a mark to anyone. */
export function compose(wanted: readonly Atom[], defined: Defined): { atoms: Atom[]; written: Written } {
  const plain = wanted.map((atom) => (atom.wraps.every(isWritten) ? atom : { ...atom, wraps: atom.wraps.filter(isWritten) }));
  let atoms = noSpacesBeforeBreaks(starred(fencesFit(trimmed(untangled(trimmed(untangled(plain)))))));
  const change = (from: Wrap, to: Wrap | null, only?: (i: number) => boolean) => {
    atoms = atoms.map((atom, i) => {
      if (!atom.wraps.includes(from) || (only && !only(i))) return atom;
      return { ...atom, wraps: to ? atom.wraps.map((one) => (one === from ? to : one)) : atom.wraps.filter((one) => one !== from) };
    });
  };
  for (let round = 0; round < 60; round++) {
    const written = write(atoms);
    const result = reads(atoms, written, defined);
    if (result.ok) return { atoms, written };
    const seen = new Map(result.found.map((atom) => [atom.at, atom]));

    // A star that is only a star, but would now start something.
    const eaten = atoms.findIndex((atom, i) => {
      if (atom.kind !== 'char' || atom.src !== atom.show || !SPECIAL.test(atom.show) || has(atom, 'code')) return false;
      const other = seen.get(written.at[i] ?? -1);
      return !other || other.show !== atom.show || other.kind !== 'char';
    });
    const literal = atoms[eaten];
    if (literal) {
      atoms[eaten] = { ...literal, src: `\\${literal.show}` };
      continue;
    }

    // A look that did not come out, tried from the least change to the most.
    const lost = atoms.findIndex((atom, i) => {
      if (atom.src === '') return false;
      const other = seen.get(written.at[i] ?? -1);
      return !other || formatsOf(other) !== formatsOf(atom);
    });
    const at = lost < 0 ? Math.min(result.at, atoms.length - 1) : lost;
    const wraps = atoms[at]?.wraps ?? [];
    const got = seen.get(written.at[at] ?? -1);
    const missing = wraps.findLast((wrap) => !got || !got.wraps.some((one) => one.format === wrap.format)) ?? wraps.at(-1);
    if (!missing) {
      // It gained one. Whatever starts it is a character before it.
      const from = atoms.findLastIndex((atom, i) => i <= at && atom.kind === 'char' && atom.src === atom.show && SPECIAL.test(atom.show) && !has(atom, 'code'));
      const start = atoms[from];
      if (!start) break;
      atoms[from] = { ...start, src: `\\${start.show}` };
      continue;
    }
    // Two italics beside each other look the same as one.
    const start = atoms.findIndex((atom) => atom.wraps.includes(missing));
    const stop = atoms.findLastIndex((atom) => atom.wraps.includes(missing));
    const twin = TRIMMED.includes(missing.format) ? [atoms[start - 1], atoms[stop + 1]].flatMap((atom) => atom?.wraps ?? []).find((wrap) => wrap.format === missing.format && wrap !== missing && !wrap.open.startsWith('<')) : undefined;
    if (twin) {
      change(missing, twin);
      continue;
    }
    if (missing.open.startsWith('_')) {
      const stars = '*'.repeat(missing.open.length);
      change(missing, { ...missing, open: stars, close: stars });
      continue;
    }
    if (TRIMMED.includes(missing.format)) {
      const first = atoms.findIndex((atom) => atom.wraps.includes(missing));
      let last = first;
      while (atoms[last + 1]?.wraps.includes(missing)) last++;
      const begins = atoms[first];
      const ends = atoms[last];
      if (ends && last > first && PUNCTUATION.test(ends.show)) {
        change(missing, null, (i) => i === last);
        atoms = trimmed(atoms);
        continue;
      }
      if (begins && last > first && PUNCTUATION.test(begins.show)) {
        change(missing, null, (i) => i === first);
        atoms = trimmed(atoms);
        continue;
      }
    }
    change(missing, null);
  }
  const written = write(atoms);
  return { atoms, written };
}

/** Code with a backtick in it needs longer marks around it. */
function fencesFit(atoms: Atom[]): Atom[] {
  let out = atoms;
  const done = new Set<Wrap>();
  for (let i = 0; i < out.length; i++) {
    const wrap = out[i]?.wraps.find((one) => one.format === 'code' && one.open.includes('`'));
    if (!wrap || done.has(wrap)) continue;
    let end = i;
    while (out[end + 1]?.wraps.includes(wrap)) end++;
    const code = out.slice(i, end + 1).map((atom) => atom.src).join('');
    const ticks = /`+/.exec(wrap.open)?.[0].length ?? 1;
    const runs = new Set([...code.matchAll(/`+/g)].map((run) => run[0].length));
    const tight = /^`|`$/.test(code) || (/^[ \n]/.test(code) && /[ \n]$/.test(code) && /[^ \n]/.test(code));
    const fits = !runs.has(ticks) && (!tight || wrap.open.length > ticks);
    done.add(wrap);
    if (fits) continue;
    let length = 1;
    while (runs.has(length)) length++;
    const fence = '`'.repeat(length);
    const fresh: Wrap = { ...wrap, open: tight ? `${fence} ` : fence, close: tight ? ` ${fence}` : fence };
    done.add(fresh);
    const last = end;
    out = out.map((atom, at) => (at >= i && at <= last && atom.wraps.includes(wrap) ? { ...atom, wraps: atom.wraps.map((one) => (one === wrap ? fresh : one)) } : atom));
  }
  return out;
}

export interface Edited {
  text: string;
  /** Where the cursor goes. */
  cursor: number;
  /** Looks the next character still gets, though the cursor is outside them. */
  carry: readonly Wrap[] | null;
}

export interface Edit {
  from: number;
  to: number;
  insert: string;
  /** Typed by hand, so Markdown in it is meant as Markdown. */
  typed: boolean;
  /** An empty line is worth keeping, as in a message. */
  lines?: boolean;
  /** Looks chosen for what comes next. Otherwise those of the place. */
  wraps?: readonly Wrap[] | undefined;
}

export const literalAtoms = (text: string, wraps: readonly Wrap[]): Atom[] =>
  [...text].map((char) => (char === '\n' ? { kind: 'soft', src: '\n', show: ' ', wraps, at: -1 } : { kind: 'char', src: char, show: char, wraps, at: -1 }));

/** Whether an atom is in this part of the text, even if only partly. */
const within = (atom: Atom, from: number, to: number) => atom.at < to && atom.at + atom.src.length > from;

export function edit(flat: string, { from, to, insert, typed, wraps, lines = false }: Edit, defined: Defined): Edited {
  const atoms = read(flat, defined);
  if (typed && !wraps) {
    const plain = asTyped(flat, atoms, { from, to, insert }, defined);
    if (plain) return plain;
  }
  const first = atoms.findIndex((atom) => within(atom, from, to));
  const start = first >= 0 ? first : atoms.filter((atom) => atom.at + atom.src.length <= from).length;
  const kept = atoms.filter((atom) => !within(atom, from, to));
  // A line in the file that lost all its words goes, with its break.
  if (!insert && to > from && !lines) while (kept.length > 0 && kept.at(-1)?.kind === 'soft') kept.pop();
  // Replacing words gives the new ones the look of the first old one.
  const place = [atoms.slice(0, start).findLast((atom) => !isSpace(atom)), atoms[start]];
  const look = wraps ? wraps.map((wrap) => sameNear(wrap, place)) : first >= 0 && insert ? (atoms[first]?.wraps ?? []) : wrapsAt(atoms, from);
  const fresh = literalAtoms(insert, look);
  const before = kept.slice(0, start);
  // A space that lost its bold gets it back once a word follows it.
  if (wraps && fresh.some((atom) => !isSpace(atom))) {
    for (let i = before.length - 1; i >= 0 && isSpace(before[i] ?? never()); i--) {
      const space = before[i];
      const rest = before.slice(0, i).findLast((atom) => !isSpace(atom));
      if (space && rest) before[i] = { ...space, wraps: [...new Set([...space.wraps, ...look.filter((wrap) => rest.wraps.includes(wrap))])] };
    }
  }
  const next = [...before, ...fresh, ...kept.slice(start)];
  const seamed = joined(joined(next, start), start + fresh.length);
  const { atoms: done, written } = compose(seamed, defined);
  const last = Math.min(start + fresh.length, done.length) - 1;
  const atom = done[last];
  const cursor = last >= 0 && atom ? (written.at[last] ?? 0) + atom.src.length : settleCursor(read(written.text, defined), 0, written.text.length);
  const lost = atom && fresh.length > 0 ? look.filter((wrap) => TRIMMED.includes(wrap.format) && !atom.wraps.some((one) => one.format === wrap.format)) : [];
  return { text: written.text, cursor, carry: lost.length > 0 ? look : null };
}

/** What is left of two paragraphs when everything between two places in them
 * goes, with something new in between. */
export function splice(head: string, from: number, tail: string, to: number, insert: string, defined: Defined, oneLine: boolean): Edited {
  const all = read(head, defined);
  const before = all.filter((atom) => atom.at + atom.src.length <= from);
  const after = read(tail, defined).filter((atom) => atom.at >= to);
  const fresh = literalAtoms(insert, all.find((atom) => atom.at >= from)?.wraps ?? wrapsAt(all, from));
  const flat = (atom: Atom): Atom => (oneLine && (atom.kind === 'soft' || atom.kind === 'hard') ? { ...atom, kind: 'char', src: ' ', show: ' ' } : atom);
  const next = [...before, ...fresh, ...after].map(flat);
  const { atoms, written } = compose(joined(joined(next, before.length), before.length + fresh.length), defined);
  const last = before.length + fresh.length - 1;
  const atom = atoms[last];
  return { text: written.text, cursor: atom ? (written.at[last] ?? 0) + atom.src.length : settleCursor(read(written.text, defined), 0, written.text.length), carry: null };
}

/** The look that is already there, rather than a second one of the same kind. */
const sameNear = (wrap: Wrap, near: (Atom | undefined)[]): Wrap =>
  near.flatMap((atom) => atom?.wraps ?? []).find((one) => one.format === wrap.format && (wrap.format !== 'link' || (one.open === wrap.open && one.close === wrap.close))) ?? wrap;

/** The edit as it is, if nothing hidden comes to light and nothing loses its
 * look. New looks are fine: that is somebody typing Markdown. */
function asTyped(flat: string, atoms: readonly Atom[], { from, to, insert }: { from: number; to: number; insert: string }, defined: Defined): Edited | null {
  const text = flat.slice(0, from) + insert + flat.slice(to);
  const shift = insert.length - (to - from);
  const found = new Map(read(text, defined).map((atom) => [atom.at, atom]));
  const old = new Map<number, Atom>();
  for (const atom of atoms) {
    const end = atom.at + atom.src.length;
    if (end <= from) old.set(atom.at, atom);
    else if (atom.at >= to) old.set(atom.at + shift, atom);
    else if (atom.at < from || end > to) return null;
  }
  const mid = from + insert.length;
  // "**bold*" reads as italics after a star, until the last star is typed.
  const marking = /[*_~`)\]>]/.test(insert);
  for (const [at, atom] of old) {
    const now = found.get(at);
    if (!now) {
      if (!SPECIAL.test(atom.show) && !isSpace(atom)) return null;
      continue;
    }
    if (!marking) for (const wrap of atom.wraps) if (isWritten(wrap) && !now.wraps.some((one) => one.format === wrap.format)) return null;
  }
  for (const [at, atom] of found) if (!old.has(at) && (at + atom.src.length <= from || at >= mid)) return null;
  return { text, cursor: mid, carry: null };
}

/** Adds or removes a look on these words. */
export function format(flat: string, from: number, to: number, wrap: Wrap, on: boolean, defined: Defined): { text: string; from: number; to: number } {
  const atoms = read(flat, defined);
  const first = atoms.findIndex((atom) => within(atom, from, to));
  const last = atoms.findLastIndex((atom) => within(atom, from, to));
  if (first < 0) return { text: flat, from, to };
  const chosen = (i: number) => i >= first && i <= last;
  const covers = (one: Wrap) => atoms.every((atom, i) => !chosen(i) || atom.wraps.includes(one));
  let next = atoms.map((atom, i): Atom => {
    if (!chosen(i)) return atom;
    let wraps = atom.wraps.filter((one) => one.format !== wrap.format);
    if (!on) {
      if (wrap.format !== 'code' || !has(atom, 'code')) return { ...atom, wraps };
      return { ...atom, wraps, kind: atom.kind };
    }
    if (wrap.format === 'code') {
      // One piece of code, rather than several with bold between them.
      wraps = wraps.filter((one) => one.format === 'link' || covers(one));
      return { ...atom, src: atom.kind === 'char' ? atom.show : atom.src, wraps: [...wraps, wrap] };
    }
    const code = wraps.findIndex((one) => one.format === 'code');
    return { ...atom, wraps: code < 0 ? [...wraps, wrap] : [...wraps.slice(0, code), wrap, ...wraps.slice(code)] };
  });
  if (on && wrap.format !== 'link') next = joined(joined(next, first), last + 1);
  const { atoms: done, written } = compose(next, defined);
  const end = done[last];
  return { text: written.text, from: written.at[first] ?? 0, to: end ? (written.at[last] ?? 0) + end.src.length : 0 };
}

/** Both halves, each with its own marks. */
export function split(flat: string, at: number, defined: Defined): [string, string] {
  const atoms = read(flat, defined);
  const cut = atoms.filter((atom) => atom.at + atom.src.length <= at).length;
  return [compose(atoms.slice(0, cut), defined).written.text, compose(atoms.slice(cut), defined).written.text];
}

/** Two paragraphs as one, and where they meet. */
export function join(a: string, b: string, defined: Defined): { text: string; at: number } {
  const before = read(a, defined);
  const atoms = joined([...before, ...read(b, defined)], before.length);
  const { atoms: done, written } = compose(atoms, defined);
  const last = done[before.length - 1];
  return { text: written.text, at: last ? (written.at[before.length - 1] ?? 0) + last.src.length : (written.at[0] ?? 0) };
}

/** Text that reads as itself, whatever is in it. */
export const literal = (text: string): string => compose(literalAtoms(text, []), () => true).written.text;
