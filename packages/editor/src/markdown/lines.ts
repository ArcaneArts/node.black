// What each line of a Markdown file is to someone reading the page: where its
// words begin, which lists and quotes it is in, and whether it shows at all.

import { ensureSyntaxTree, syntaxTree } from '@codemirror/language';
import { type EditorState, Facet, type Line, StateEffect, StateField, type Transaction } from '@codemirror/state';
import type { SyntaxNode, Tree } from '@lezer/common';
import { type Defined, read } from './inline.ts';
import { type Addresses, definitions } from './outline.ts';

export type Kind =
  /** Nothing on it but spaces and quote marks. */
  | 'blank'
  | 'words'
  | 'heading'
  /** The "===" under a heading. */
  | 'under'
  | 'code'
  | 'fence'
  | 'table'
  | 'rule'
  /** HTML, comments and link addresses, shown as they are. */
  | 'raw'
  | 'front';

export interface Item {
  node: SyntaxNode;
  /** The "-" or "1." */
  mark: { from: number; to: number };
  ordered: boolean;
  /** Whether it starts on this line. */
  starts: boolean;
}

export interface LineInfo {
  line: Line;
  kind: Kind;
  /** Where its words begin, after everything hidden. */
  start: number;
  /** 1 to 6 for a heading. */
  level: number;
  /** The paragraph, heading, table or code this line is part of. */
  leaf: SyntaxNode | null;
  /** Whether it is the first line of that. */
  first: boolean;
  quotes: number;
  /** From the outside in. */
  items: Item[];
  /** The "[ ]" on this line. */
  task: { from: number; to: number; done: boolean } | null;
  /** The "[^1]:" on this line. */
  footnote: { from: number; to: number } | null;
}

const LEAVES: Record<string, Kind> = {
  Paragraph: 'words', Task: 'words', FencedCode: 'code', CodeBlock: 'code', Table: 'table', HorizontalRule: 'rule',
  HTMLBlock: 'raw', CommentBlock: 'raw', ProcessingInstructionBlock: 'raw', LinkReference: 'raw', FrontMatter: 'front',
};

/** What an edit needs to know about: its line, and the rest of a long list. */
const AHEAD = 20_000;

/** The parsed file, at least a little past here. An edit waits for it, because
 * half a list looks like a different list. */
export function treeTo(state: EditorState, to: number): Tree {
  const known = syntaxTree(state);
  const goal = Math.min(to + AHEAD, state.doc.length);
  return known.length >= goal ? known : (ensureSyntaxTree(state, goal, 2000) ?? syntaxTree(state));
}

const isSpace = (char: string) => char === ' ' || char === '\t';

function skipSpace(text: string, from: number, most = Number.POSITIVE_INFINITY): number {
  let at = from;
  while (at < text.length && at - from < most && isSpace(text.charAt(at))) at++;
  return at;
}

/** Steps over space up to a column. A tab reaches to the next four. */
function skipTo(text: string, from: number, goal: number): number {
  let at = from;
  let column = columnAt(text, from);
  while (at < text.length && column < goal && isSpace(text.charAt(at))) {
    column += text.charAt(at) === '\t' ? 4 - (column % 4) : 1;
    at++;
  }
  return at;
}

export function columnAt(text: string, to: number): number {
  let column = 0;
  for (let i = 0; i < to; i++) column += text.charAt(i) === '\t' ? 4 - (column % 4) : 1;
  return column;
}

/** How far the words of an item are from its mark. */
export function itemWidth(state: EditorState, mark: { from: number; to: number }): number {
  const line = state.doc.lineAt(mark.from);
  const after = skipSpace(line.text, mark.to - line.from);
  const empty = after >= line.text.length;
  const start = columnAt(line.text, mark.from - line.from);
  const end = columnAt(line.text, empty ? mark.to - line.from : after);
  // Five or more spaces is one space, and code after it.
  return end - columnAt(line.text, mark.to - line.from) > 4 || empty ? columnAt(line.text, mark.to - line.from) - start + 1 : end - start;
}

/** A line whose marks show because somebody is typing them, such as "```js". */
export const setRaw = StateEffect.define<number | null>({ map: (at, changes) => (at === null ? null : changes.mapPos(at, -1)) });
export const rawLine = StateField.define<number | null>({
  create: () => null,
  update(value, tr) {
    let next = value === null ? null : tr.changes.mapPos(value, -1);
    for (const effect of tr.effects) if (effect.is(setRaw)) next = effect.value;
    if (next === null) return null;
    const line = tr.newDoc.lineAt(Math.min(next, tr.newDoc.length));
    const { head } = tr.newSelection.main;
    return head < line.from || head > line.to ? null : line.from;
  },
});

/** Whether every new line in the text is one on the page, as in a message. Each
 * line is then edited on its own. */
export const breaking = Facet.define<boolean, boolean>({ combine: (all) => all.some(Boolean) });

/** Whether the settings at the top of the file are open to be changed. */
export const toggleFront = StateEffect.define<boolean>();
export const frontOpen = StateField.define<boolean>({
  create: () => false,
  update: (open, tr) => tr.effects.reduce((value, effect) => (effect.is(toggleFront) ? effect.value : value), open),
});

/** Whether this is the empty line after a line break that has no words yet.
 * Markdown knows no such thing, so it lasts only while the cursor is there. */
export function isOpenBreak(state: EditorState, line: Line): boolean {
  return line.number > 1 && state.field(rawLine, false) === line.from && !line.text.replace(/[\s>]/g, '') && /(?:^|[^\\])\\$/.test(state.doc.line(line.number - 1).text);
}

/** A mark with nothing after it yet: "-", "1.", "#" or ">". */
export const BARE_MARK = /^((?:[\s>]|[-+*]\s|\d{1,9}[.)]\s)*)(?:[-+*]|\d{1,9}[.)]|#{1,6}|>)$/;

/** The column the words of an item begin at. */
export const itemColumn = (state: EditorState, mark: { from: number; to: number }): number => {
  const line = state.doc.lineAt(mark.from);
  return columnAt(line.text, mark.from - line.from) + itemWidth(state, mark);
};

export function describe(state: EditorState, line: Line, tree = treeTo(state, line.to)): LineInfo {
  const { text } = line;
  const bare = state.field(rawLine, false) === line.from ? BARE_MARK.exec(text) : null;
  const most = bare ? (bare[1] ?? '').length : text.length;
  const base = { line, level: 0, leaf: null, first: false, task: null, footnote: null } as const;
  // Look at the last thing on the line that is not a space, which is inside all of its containers.
  const end = text.trimEnd().length;
  let node: SyntaxNode | null = end > 0 ? tree.resolve(line.from + end, -1) : tree.resolve(line.from, 1);
  let leaf: SyntaxNode | null = null;
  const around: SyntaxNode[] = [];
  for (; node; node = node.parent) {
    if (node.name in LEAVES || /^(ATX|Setext)Heading/.test(node.name)) leaf = node;
    else if (node.name === 'Blockquote' || node.name === 'ListItem' || node.name === 'Footnote') around.unshift(node);
  }
  let at = 0;
  let quotes = 0;
  const items: Item[] = [];
  let footnote: LineInfo['footnote'] = null;
  for (const container of around) {
    if (bare && at >= most) break;
    if (container.name === 'Blockquote') {
      const mark = skipSpace(text, at);
      if (text.charAt(mark) !== '>') continue;
      quotes += 1;
      at = mark + 1;
      if (isSpace(text.charAt(at))) at += 1;
      continue;
    }
    const mark = container.getChild(container.name === 'ListItem' ? 'ListMark' : 'FootnoteMark');
    if (!mark) continue;
    const starts = mark.from >= line.from && mark.to <= line.to;
    if (starts) {
      const after = mark.to - line.from;
      const words = skipSpace(text, after);
      at = words >= text.length ? words : after + Math.min(words - after, words - after > 4 ? 1 : 4);
    } else at = skipTo(text, at, container.name === 'ListItem' ? itemColumn(state, mark) : columnAt(text, at) + 4);
    if (container.name === 'ListItem') items.push({ node: container, mark: { from: mark.from, to: mark.to }, ordered: container.parent?.name === 'OrderedList', starts });
    else if (starts) footnote = { from: mark.from, to: mark.to };
  }
  const known = { ...base, quotes, items, footnote };
  if (bare) return { ...known, kind: 'words', start: line.from + most, first: true };
  if (isOpenBreak(state, line)) return { ...known, kind: 'words', start: line.to, first: true };
  const here = skipSpace(text, at);
  const inside = leaf && leaf.from <= line.to && leaf.to >= line.from ? leaf : null;
  if (here >= text.length && (!inside || !['code', 'raw', 'front'].includes(LEAVES[inside.name] ?? ''))) {
    // An item with nothing in it yet is still an item. So is a footnote.
    const empty = items.at(-1)?.starts || footnote !== null;
    return { ...known, kind: empty ? 'words' : 'blank', start: line.to, first: empty };
  }
  if (!inside) return { ...known, kind: 'words', start: line.from + here, first: true };

  const first = state.doc.lineAt(inside.from).number === line.number;
  const heading = /^(ATX|Setext)Heading(\d)$/.exec(inside.name);
  if (heading) {
    const level = Number(heading[2]);
    if (heading[1] === 'Setext') {
      const mark = inside.lastChild;
      const under = mark?.name === 'HeaderMark' && mark.from >= line.from && mark.to <= line.to;
      return { ...known, kind: under ? 'under' : 'heading', level, leaf: inside, first, start: line.from + here };
    }
    const mark = inside.firstChild;
    return { ...known, kind: 'heading', level, leaf: inside, first, start: line.from + skipSpace(text, (mark?.to ?? line.from) - line.from) };
  }
  const kind = LEAVES[inside.name] ?? 'words';
  if (kind === 'words') {
    const marker = inside.name === 'Task' && first ? inside.getChild('TaskMarker') : null;
    if (!marker) return { ...known, kind, leaf: inside, first, start: line.from + here };
    const done = /x/i.test(text.slice(marker.from - line.from, marker.to - line.from));
    return { ...known, kind, leaf: inside, first, start: line.from + skipSpace(text, marker.to - line.from), task: { from: marker.from, to: marker.to, done } };
  }
  if (kind === 'code') {
    if (inside.name === 'CodeBlock') return { ...known, kind, leaf: inside, first, start: line.from + skipTo(text, at, columnAt(text, at) + 4) };
    const marks = inside.getChildren('CodeMark');
    const open = marks[0];
    const fence = marks.some((mark) => mark.from >= line.from && mark.to <= line.to);
    const indent = open ? columnAt(text, 0) + Math.max(0, open.from - state.doc.lineAt(open.from).from - columnAtContainer(state, open.from, around)) : 0;
    return { ...known, kind: fence ? 'fence' : 'code', leaf: inside, first, start: fence ? line.from + here : line.from + skipTo(text, at, columnAt(text, at) + indent) };
  }
  return { ...known, kind, leaf: inside, first, start: line.from + (kind === 'raw' ? at : here) };
}

/** Where a container's contents begin on the line of a fence. */
function columnAtContainer(state: EditorState, fence: number, around: SyntaxNode[]): number {
  const line = state.doc.lineAt(fence);
  let at = 0;
  for (const container of around) {
    if (container.name === 'Blockquote') {
      const mark = skipSpace(line.text, at);
      if (line.text.charAt(mark) === '>') at = mark + (isSpace(line.text.charAt(mark + 1)) ? 2 : 1);
      continue;
    }
    const mark = container.getChild(container.name === 'ListItem' ? 'ListMark' : 'FootnoteMark');
    if (!mark) continue;
    at = mark.from >= line.from ? skipSpace(line.text, mark.to - line.from) : skipTo(line.text, at, container.name === 'ListItem' ? itemColumn(state, mark) : columnAt(line.text, at) + 4);
  }
  return at;
}

export const spaces = (many: number): string => ' '.repeat(Math.max(0, many));

/** The first line of the paragraph or block this line is in. */
export const top = (state: EditorState, info: LineInfo): LineInfo => (info.leaf ? describe(state, state.doc.lineAt(info.leaf.from)) : info);

/** What a line has to start with to be in the same lists and quotes, without
 * starting another item. */
export function sameLead(state: EditorState, info: LineInfo): string {
  const first = top(state, info);
  const { line } = first;
  let lead = line.text.slice(0, bodyOf(first) - line.from);
  for (const item of first.items) {
    if (!item.starts) continue;
    const from = item.mark.from - line.from;
    lead = lead.slice(0, from) + spaces(item.mark.to - item.mark.from) + lead.slice(item.mark.to - line.from);
  }
  if (first.footnote) lead = `${lead.slice(0, first.footnote.from - line.from)}    `;
  return lead;
}

/** Where the contents of the innermost list or quote begin on a line, before a
 * "#" or a checkbox. */
export function bodyOf(info: LineInfo): number {
  if (info.task) return info.task.from;
  const mark = info.kind === 'heading' && info.leaf?.name.startsWith('ATX') ? info.leaf.from : null;
  if (info.leaf?.name === 'CodeBlock') {
    // The four spaces are what makes it code.
    const before = info.line.text.slice(0, info.start - info.line.from);
    return info.start - (/(?:\t| {1,4})$/.exec(before)?.[0].length ?? 0);
  }
  return mark ?? info.start;
}

export const infoAt = (state: EditorState, at: number): LineInfo => describe(state, state.doc.lineAt(at));

/**
 * A blank line either keeps two paragraphs apart, or is an empty paragraph of
 * its own. Every second one is: "a", blank, blank, blank, "b" has one empty
 * paragraph in the middle.
 */
export function isEmptyParagraph(state: EditorState, info: LineInfo): boolean {
  if (info.kind !== 'blank') return false;
  if (state.facet(breaking)) return true;
  const { doc } = state;
  const alike = (number: number) => {
    if (number < 1 || number > doc.lines) return false;
    const { text } = doc.line(number);
    return /^[\s>]*$/.test(text) && (text.match(/>/g)?.length ?? 0) === info.quotes;
  };
  const { number } = info.line;
  let before = 0;
  while (alike(number - before - 1)) before++;
  const top = number - before - 1;
  const start = top < 1 || quotesOf(doc.line(top).text) < info.quotes;
  const end = !alike(number + 1);
  const bottom = number + 1;
  const closes = end && (bottom > doc.lines || quotesOf(doc.line(bottom).text) < info.quotes);
  return before % 2 === (start ? 0 : 1) && (!end || closes);
}

const quotesOf = (text: string) => /^[\s>]*/.exec(text)?.[0].match(/>/g)?.length ?? 0;

/** Spaces on an empty line that would make code of whatever is written there. */
export function excess(state: EditorState, info: LineInfo): { from: number; to: number } | null {
  if (info.kind !== 'blank') return null;
  const { line } = info;
  let at = /^(?:[ \t]*> ?)*/.exec(line.text)?.[0].length ?? 0;
  for (const item of info.items) at = skipTo(line.text, at, itemColumn(state, item.mark));
  return line.from + at < line.to ? { from: line.from + at, to: line.to } : null;
}

/** Whether the cursor can be on it. The rest is hidden, or is one whole thing. */
export function isOpen(state: EditorState, info: LineInfo): boolean {
  if (state.field(rawLine, false) === info.line.from) return true;
  if (info.kind === 'blank') return isEmptyParagraph(state, info);
  if (info.kind === 'front') return state.field(frontOpen, false) === true && !/^(?:---|\.\.\.)\s*$/.test(info.line.text);
  return info.kind === 'words' || info.kind === 'heading' || info.kind === 'code' || info.kind === 'raw';
}

/** A paragraph or heading as one text without what its lines start with. */
export interface Flat {
  text: string;
  /** Each line: where it is in the text, and where in the file. */
  parts: { at: number; from: number; to: number }[];
  info: LineInfo;
}

/** The words this line is part of. Null for code, tables and the like. */
export function flatAt(state: EditorState, info: LineInfo): Flat | null {
  if (info.kind === 'blank' || (info.kind === 'words' && !info.leaf)) return { text: info.line.text.slice(info.start - info.line.from), parts: [{ at: 0, from: info.start, to: info.line.to }], info };
  if ((info.kind !== 'words' && info.kind !== 'heading') || !info.leaf) return null;
  const { doc } = state;
  const first = doc.lineAt(info.leaf.from);
  const last = doc.lineAt(info.leaf.to);
  const parts: Flat['parts'] = [];
  let text = '';
  let top = info;
  for (let number = first.number; number <= last.number; number++) {
    const one = number === info.line.number ? info : describe(state, doc.line(number));
    if (one.kind === 'under') break;
    if (number === first.number) top = one;
    const held = number === last.number && number < doc.lines && isOpenBreak(state, doc.line(number + 1));
    const to = one.kind === 'heading' ? wordsEnd(one) : one.line.to - (held ? 1 : 0);
    if (parts.length > 0) text += '\n';
    parts.push({ at: text.length, from: Math.min(one.start, to), to });
    text += doc.sliceString(Math.min(one.start, to), to);
  }
  const whole = { text, parts, info: top };
  return parts.length > 1 && state.facet(breaking) ? oneLine(state, whole, info) : whole;
}

/** Only the line this is about, or a few if bold goes on from one to the next. */
function oneLine(state: EditorState, { text, parts, info: top }: Flat, info: LineInfo): Flat {
  const held = new Set(read(text, definedIn(state)).filter((atom) => atom.kind === 'soft' && atom.wraps.length > 0).map((atom) => atom.at));
  const at = parts.findIndex((part) => info.line.from <= part.to && part.from <= info.line.to);
  let first = Math.max(0, at);
  let last = first;
  const cut = (i: number) => !held.has((parts[i + 1]?.at ?? 0) - 1);
  while (first > 0 && !cut(first - 1)) first--;
  while (last < parts.length - 1 && !cut(last)) last++;
  const start = parts[first]?.at ?? 0;
  const own = parts.slice(first, last + 1).map((part) => ({ ...part, at: part.at - start }));
  const end = own.at(-1);
  return { text: text.slice(start, start + (end ? end.at + end.to - end.from : 0)), parts: own, info: first === 0 ? top : info };
}

/** "# Title ##" ends after "Title". */
function wordsEnd({ line, leaf, start }: LineInfo): number {
  const mark = leaf?.name.startsWith('ATX') ? leaf.lastChild : null;
  if (!mark || mark.name !== 'HeaderMark' || mark.from < start) return line.to;
  return Math.max(start, line.from + line.text.slice(0, mark.from - line.from).trimEnd().length);
}

export function toFlat({ parts }: Pick<Flat, 'parts'>, at: number): number {
  for (const part of parts) {
    if (at < part.from) return part.at;
    if (at <= part.to) return part.at + at - part.from;
  }
  const last = parts.at(-1);
  return last ? last.at + last.to - last.from : 0;
}

export function toFile({ parts }: Pick<Flat, 'parts'>, at: number): number {
  const part = parts.findLast((one) => one.at <= at) ?? parts[0];
  return part ? Math.min(part.to, part.from + at - part.at) : 0;
}

/** The names that some line gives an address to. Kept, because it reads the whole file. */
function definitionsOf(doc: EditorState['doc']): Addresses {
  let known = KNOWN.get(doc);
  if (!known) KNOWN.set(doc, (known = definitions(doc.iterLines())));
  return known;
}

const KNOWN = new WeakMap<object, Addresses>();

const same = (a: Addresses, b: Addresses) => a.size === b.size && [...a].every(([name, address]) => b.get(name) === address);

const touches = (tr: Transaction) => {
  let found = false;
  tr.changes.iterChangedRanges((fromA, toA, fromB, toB) => {
    const lines = (doc: EditorState['doc'], from: number, to: number) => doc.sliceString(doc.lineAt(from).from, Math.min(doc.length, doc.lineAt(to).to + 400));
    found ||= lines(tr.startState.doc, fromA, toA).includes(']:') || lines(tr.newDoc, fromB, toB).includes(']:');
  });
  return found;
};

/** The names that some line gives an address to, for "[words][name]". */
export const names = StateField.define<Addresses>({
  create: (state) => definitionsOf(state.doc),
  update(old, tr) {
    if (!tr.docChanged || !touches(tr)) return old;
    const now = definitionsOf(tr.newDoc);
    return same(old, now) ? old : now;
  },
});

export const namesIn = (state: EditorState): Addresses => state.field(names, false) ?? definitionsOf(state.doc);

/** Whether "[words]" is a link because some line says where it goes. */
export function definedIn(state: EditorState): Defined {
  const known = namesIn(state);
  return (label) => known.has(label);
}
