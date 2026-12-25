// Every edit passes through here, whatever made it: a key, a phone's keyboard,
// dictation, dragging, cutting. It is applied to what someone sees, and the
// marks around it are put right in the same step.

import { diff } from '@codemirror/merge';
import { Annotation, type ChangeSet, EditorSelection, EditorState, type Extension, type Line, StateEffect, StateField, Transaction, type TransactionSpec } from '@codemirror/state';
import { type Defined, edit, type Format, read, settleCursor, splice, type Wrap, wrapsAt } from './inline.ts';
import { BARE_MARK, breaking, columnAt, definedIn, describe, excess, type Flat, flatAt, infoAt, isEmptyParagraph, isOpen, isOpenBreak, itemColumn, type LineInfo, rawLine, sameLead, setRaw, toFile, toFlat } from './lines.ts';

/** This change already says exactly what the file should say. */
export const exact = Annotation.define<boolean>();

/** Looks chosen for the next character, by a shortcut or by typing on after a
 * space that could not be bold. */
export const setPending = StateEffect.define<readonly Wrap[] | null>();
export const pending = StateField.define<readonly Wrap[] | null>({
  create: () => null,
  update(value, tr) {
    for (const effect of tr.effects) if (effect.is(setPending)) return effect.value;
    return tr.docChanged || tr.selection ? null : value;
  },
});



interface Piece {
  from: number;
  to: number;
  insert: string;
}

/** A change to the words, with where it is in the new ones. */
interface Rewritten extends Piece {
  at: number;
}

/** The smallest change that turns the old words into the new ones. */
export function rewrite(flat: Pick<Flat, 'text' | 'parts'>, text: string): Rewritten[] {
  if (text === flat.text) return [];
  return diff(flat.text, text, { scanLimit: 200 }).map(({ fromA, toA, fromB, toB }) => ({ from: toFile(flat, fromA), to: toFile(flat, toA), insert: text.slice(fromB, toB), at: fromB }));
}

/** Where a place in the new words is in the changed file. */
export function landed(flat: Pick<Flat, 'text' | 'parts'>, changes: readonly Rewritten[], set: ChangeSet, at: number): number {
  let shift = 0;
  for (const one of changes) {
    if (at < one.at) break;
    if (at <= one.at + one.insert.length) return set.mapPos(one.from, -1) + at - one.at;
    shift += one.insert.length - (toFlat(flat, one.to) - toFlat(flat, one.from));
  }
  return set.mapPos(toFile(flat, at - shift), 1);
}

/** What would start a list, a heading or a quote at the beginning of a line. */
const STARTS = /^( {0,3})(?:(#{1,6})(?=\s|$)|([-+*])(?=\s|$)|(\d{1,9})([.)])(?=\s|$)|(>)|(`{3,}|~{3,})|((?:[-*_] *){3,})$|(=+|-+) *$|(\[[^\]]+\]:))/;

/** Keeps words that only look like a list from becoming one. */
export const guarded = (text: string): string => guardedWith(text, 0).text;

function guardedWith(text: string, cursor: number): { text: string; cursor: number } {
  let start = 0;
  let moved = cursor;
  const lines = text.split('\n').map((line) => {
    const found = STARTS.exec(line);
    const at = found ? (found[1] ?? '').length + (found[4] ?? '').length : -1;
    if (at >= 0 && start + at < cursor) moved += 1;
    start += line.length + 1;
    return at < 0 ? line : `${line.slice(0, at)}\\${line.slice(at)}`;
  });
  return { text: lines.join('\n'), cursor: moved };
}

const MOST = 40_000;

interface Settled {
  changes: Piece[];
  /** Whether the paragraph now ends in a line break with nothing after it. */
  open?: boolean;
  /** Where the cursor goes, once all changes are known. */
  cursor: ((set: ChangeSet) => number) | null;
  carry: readonly Wrap[] | null;
}

/** An edit within one paragraph. Null when it is right as it is. */
function inOne(state: EditorState, flat: Flat, piece: Piece, typed: boolean, look: readonly Wrap[] | null, defined: Defined): Settled | null {
  const from = toFlat(flat, piece.from);
  const to = toFlat(flat, piece.to);
  // Four spaces at the start would turn a paragraph into code.
  if (typed && from === 0 && to === 0 && /^[ \t]+$/.test(piece.insert) && flat.info.kind !== 'heading') return { changes: [], cursor: () => piece.from, carry: null };
  const done = edit(flat.text, { from, to, insert: piece.insert, typed, wraps: look ?? undefined, lines: state.facet(breaking) }, defined);
  let { text, cursor } = done;
  if (!typed && flat.info.kind !== 'heading' && !STARTS.test(firstLine(flat.text)) && STARTS.test(firstLine(text))) ({ text, cursor } = guardedWith(text, cursor));
  const { leaf } = flat.info;
  const gone = text.trim() === '';
  const spare = excess(state, flat.info);
  const gap: Piece[] = gone ? [...standing(state, flat.info), ...closer(state, flat.info)] : [];
  if (spare && piece.insert.trim()) gap.push({ ...spare, insert: '' });
  // The "===" goes with the last word over it.
  const under = gone && leaf?.name.startsWith('Setext') ? [{ from: flat.parts.at(-1)?.to ?? leaf.to, to: leaf.to, insert: '' }] : [];
  const open = /(?:^|[^\\])\\\n\s*$/.test(text);
  if (gap.length === 0 && under.length === 0 && !open && !done.carry && cursor === from + piece.insert.length && text === flat.text.slice(0, from) + piece.insert + flat.text.slice(to)) return null;
  const changes = rewrite(flat, text);
  return { changes: [...gap, ...changes, ...under], cursor: (set) => landed(flat, changes, set, cursor), carry: done.carry, open };
}

/** An empty item cannot have a blank line before the rest of it. */
function closer(state: EditorState, { line, items }: LineInfo): Piece[] {
  const item = items.at(-1);
  if (!item?.starts || item.node.to <= line.to) return [];
  const { doc } = state;
  let end = line;
  while (end.number < doc.lines && !doc.line(end.number + 1).text.replace(/[\s>]/g, '')) end = doc.line(end.number + 1);
  return end.number > line.number ? [{ from: line.to, to: end.to, insert: '' }] : [];
}

/** An empty item right under words would be read as more words, so it gets a
 * blank line over it. */
function standing(state: EditorState, { line, items }: LineInfo): Piece[] {
  const item = items.at(-1);
  if (!item?.starts || item.node.prevSibling || line.number < 2 || !/[^\s>]/.test(state.doc.line(line.number - 1).text)) return [];
  return [{ from: line.from, to: line.from, insert: `${/^[\s>]*/.exec(line.text)?.[0].trimEnd() ?? ''}\n` }];
}

/** Whether these letters are only in the file: in an address, or in part of a
 * comment. Nobody deletes those by hand, but replacing a word everywhere does. */
function unseen(text: string, from: number, to: number, defined: Defined): boolean {
  const touched = read(text, defined).filter((atom) => atom.at < to && atom.at + atom.src.length > from);
  const [only] = touched;
  return !only || (touched.length === 1 && only.kind === 'object' && (from > only.at || to < only.at + only.src.length));
}

const firstLine = (text: string) => text.split('\n', 1)[0] ?? '';

/** Removing from one paragraph into another joins what is left of both. */
function across(state: EditorState, piece: Piece, a: LineInfo, b: LineInfo, defined: Defined): Settled {
  const first = flatAt(state, a);
  const last = flatAt(state, b);
  const setext = (info: LineInfo) => info.leaf?.name.startsWith('Setext') ?? false;
  if (first && !piece.insert && (last || b.first) && (a.kind === 'blank' || (a.first && piece.from <= (first.parts[0]?.from ?? 0) && piece.to <= b.start))) {
    // Nothing is left of the first one, so the next one stays what it is.
    const changes: Piece[] = [{ from: a.line.from, to: b.line.from, insert: '' }, ...raised(state, a, b), ...recounted(state, a, b)];
    if (last) changes.push(...rewrite(last, edit(last.text, { from: 0, to: toFlat(last, piece.to), insert: '', typed: false }, defined).text));
    return { changes, cursor: (set) => set.mapPos(last ? toFile(last, toFlat(last, piece.to)) : b.start, 1), carry: null };
  }
  if (first && last) {
    const from = toFlat(first, piece.from);
    const to = toFlat(last, piece.to);
    const heading = first.info.kind === 'heading';
    const whole = splice(first.text, from, last.text, to, piece.insert, defined, heading);
    const { text, cursor } = heading || STARTS.test(firstLine(first.text)) ? whole : guardedWith(whole.text, whole.cursor);
    // What stays, as one text with a hole in it where the rest was.
    const parts: Flat['parts'] = [];
    for (const part of first.parts) if (part.at <= from) parts.push({ at: part.at, from: part.from, to: Math.min(part.to, piece.from) });
    for (const part of last.parts) if (part.at + part.to - part.from >= to) parts.push({ at: from + Math.max(0, part.at - to), from: Math.max(part.from, piece.to), to: part.to });
    const left = { text: first.text.slice(0, from) + last.text.slice(to), parts };
    const words = rewrite(left, text);
    const over = words.filter((one) => one.from < piece.to && one.to > piece.from);
    const changes: Piece[] = words.filter((one) => !over.includes(one));
    if (over.length === 0) changes.push({ ...piece, insert: '' });
    else changes.push({ from: Math.min(piece.from, ...over.map((one) => one.from)), to: Math.max(piece.to, ...over.map((one) => one.to)), insert: over.map((one) => one.insert).join('') });
    const end = last.parts.at(-1)?.to ?? piece.to;
    const rest = setext(b) && b.leaf ? b.leaf.to : last.info.kind === 'heading' ? state.doc.lineAt(end).to : end;
    if (rest > end) changes.push({ from: end, to: rest, insert: '' });
    changes.push(...counted(state, a, b), ...orphans(state, a, b));
    if (text.trim() === '') changes.push(...standing(state, a));
    // The rest of a quoted paragraph is not in a quote any more.
    if (a.quotes !== b.quotes) for (const part of last.parts.slice(1)) if (part.from > piece.to) changes.push({ from: state.doc.lineAt(part.from).from, to: part.from, insert: sameLead(state, a) });
    if (setext(a)) changes.push({ from: first.parts[0]?.from ?? a.start, to: first.parts[0]?.from ?? a.start, insert: `${'#'.repeat(a.level)} ` });
    return { changes, cursor: (set) => landed(left, words, set, cursor), carry: null };
  }
  // Code and the like keep their edges. Words before or after them are cut.
  const changes: Piece[] = [];
  if (first) {
    const from = toFlat(first, piece.from);
    changes.push(...rewrite(first, edit(first.text, { from, to: first.text.length, insert: piece.insert, typed: false }, defined).text));
  } else changes.push({ from: piece.from, to: Math.max(piece.from, lastOf(state, a)), insert: piece.insert });
  const top = state.doc.lineAt(first ? (first.parts.at(-1)?.to ?? piece.from) : endOf(state, a));
  const bottom = state.doc.lineAt(last ? (last.parts[0]?.from ?? piece.to) : (b.leaf?.from ?? piece.to));
  if (bottom.number > top.number + 1) {
    const apart = !state.doc.line(bottom.number - 1).text.replace(/[\s>]/g, '');
    if (!apart) changes.push({ from: top.to, to: bottom.from - 1, insert: '\n' });
    else if (bottom.number > top.number + 2) changes.push({ from: top.to, to: state.doc.line(bottom.number - 2).to, insert: '' });
  }
  if (last) changes.push(...rewrite(last, edit(last.text, { from: 0, to: toFlat(last, piece.to), insert: '', typed: false }, defined).text));
  else changes.push({ from: Math.min(firstOf(state, b), piece.to), to: piece.to, insert: '' });
  return { changes, cursor: (set) => set.mapPos(piece.from, -1) + piece.insert.length, carry: null };
}

/** What was inside an item that goes away moves out, or its indentation would
 * make it code. */
function orphans(state: EditorState, a: LineInfo, b: LineInfo): Piece[] {
  const kept = new Set(a.items.map((item) => item.node.from));
  const gone = b.items.find((item) => !kept.has(item.node.from));
  if (!gone) return [];
  const { doc } = state;
  const inner = a.quotes === b.quotes ? a.items.at(-1) : undefined;
  const goal = inner ? itemColumn(state, inner.mark) : 0;
  const next = doc.lineAt(b.leaf?.to ?? b.line.to).number + 1;
  const gap = next <= doc.lines ? unfollowable(doc.line(next)) : [];
  return [...gap, ...movedLeft(state, next, doc.lineAt(gone.node.to).number, goal, 4)];
}

/** A blank line before an item that Markdown would not start right after words:
 * an empty one, or one that does not count from 1. */
function unfollowable(line: Line): Piece[] {
  const found = /^([\s>]*)(?:[-+*]|(\d{1,9})[.)])(?:[ \t]+(\S?)|$)/.exec(line.text);
  if (!found || (found[3] && (found[2] === undefined || Number(found[2]) === 1))) return [];
  return [{ from: line.from, to: line.from, insert: `${(found[1] ?? '').trimEnd()}\n` }];
}

/** An item that takes the place of another one takes its number. */
function recounted(state: EditorState, a: LineInfo, b: LineInfo): Piece[] {
  const old = a.items.findLast((item) => item.starts);
  const own = b.items.find((item) => item.starts);
  if (!old?.ordered || !own?.ordered || old.node.prevSibling) return [];
  const number = (mark: { from: number; to: number }) => Number.parseInt(state.sliceDoc(mark.from, mark.to), 10);
  const out: Piece[] = [];
  let next = number(old.mark);
  let last = number(own.mark) - 1;
  for (let item: typeof own.node | null = own.node; item; item = item.nextSibling) {
    const mark = item.getChild('ListMark');
    if (!mark) continue;
    if (number(mark) !== last + 1) break;
    last = number(mark);
    const insert = String(next++);
    if (insert.length === mark.to - 1 - mark.from) out.push({ from: mark.from, to: mark.to - 1, insert });
  }
  if (!state.sliceDoc(own.mark.to, b.line.to).trim() && a.line.number > 1 && state.doc.line(a.line.number - 1).text.trim()) out.unshift({ from: b.line.from, to: b.line.from, insert: '\n' });
  return out;
}

/** The same when all of the first block goes and the second takes its place. */
function raised(state: EditorState, a: LineInfo, b: LineInfo): Piece[] {
  const outer = b.items.find((item) => !item.starts);
  const { doc } = state;
  const goal = a.line.text.length - a.line.text.trimStart().length;
  if (!outer || a.quotes !== b.quotes || a.quotes > 0) return [];
  return movedLeft(state, b.line.number, doc.lineAt(outer.node.to).number, goal, 1);
}

/** Moves lines left as a whole, if the first of them is too far in. */
function movedLeft(state: EditorState, first: number, last: number, goal: number, least: number): Piece[] {
  const { doc } = state;
  const out: Piece[] = [];
  let by: number | null = null;
  for (let number = first; number <= last; number++) {
    const line = doc.line(number);
    const lead = /^(?:[ \t]*> ?)*/.exec(line.text)?.[0].length ?? 0;
    const words = line.text.slice(lead);
    if (!words.trim()) continue;
    const room = words.length - words.trimStart().length;
    const column = columnAt(words, room);
    by ??= column - goal;
    if (by < least) return [];
    out.push({ from: line.from + lead, to: line.from + lead + room, insert: ' '.repeat(Math.max(0, column - by)) });
  }
  return out;
}

/** Numbers under an item that goes away count on from what is above them. */
function counted(state: EditorState, a: LineInfo, b: LineInfo): Piece[] {
  const gone = b.items.findLast((item) => item.starts);
  if (!gone?.ordered) return [];
  const number = (mark: { from: number; to: number }) => Number.parseInt(state.sliceDoc(mark.from, mark.to), 10);
  const same = a.items.find((item) => item.node.parent?.from === gone.node.parent?.from && item.ordered);
  const first = gone.node.parent?.getChild('ListItem')?.getChild('ListMark');
  let next = same ? number(same.mark) + 1 : first ? number(first) : 1;
  const out: Piece[] = [];
  let last = number(gone.mark);
  for (let item = gone.node.nextSibling; item; item = item.nextSibling) {
    const mark = item.getChild('ListMark');
    if (!mark) continue;
    if (out.length === 0 && !same && !item.lastChild?.name.match(/Paragraph|Task|List|Heading/)) {
      const line = state.doc.lineAt(mark.from);
      out.push({ from: line.from, to: line.from, insert: `${/^[\s>]*/.exec(line.text)?.[0].trimEnd() ?? ''}\n` });
    }
    // Only a list that counts is counted again.
    if (number(mark) !== last + 1) return [];
    last = number(mark);
    const insert = String(next++);
    if (insert.length === mark.to - 1 - mark.from) out.push({ from: mark.from, to: mark.to - 1, insert });
  }
  return out;
}

/** Hidden things are deleted whole or not at all. Half a fence would turn the
 * rest of the page into code, and half a "- " would be a dash. */
function onWords(state: EditorState, piece: Piece): Piece {
  if (piece.from === piece.to) return piece;
  const { doc } = state;
  const a = infoAt(state, piece.from);
  let b = infoAt(state, piece.to);
  let { from, to } = piece;
  const apart = (info: LineInfo) => info.kind === 'blank' && !isEmptyParagraph(state, info);
  if (apart(b)) {
    while (b.line.number > 1 && apart(b)) b = describe(state, doc.line(b.line.number - 1));
    to = b.line.to;
  }
  if (b.kind === 'under') {
    b = describe(state, doc.line(b.line.number - 1));
    to = b.line.to;
  }
  // A rule or a table is one thing.
  const solid = (info: LineInfo) => info.kind === 'rule' || info.kind === 'table' || info.kind === 'front';
  // Within one of them it is a change somebody means, such as replacing a word.
  if (solid(a) && a.leaf && b.leaf && a.leaf.from === b.leaf.from) return piece;
  if (solid(a) && a.leaf) from = Math.min(from, a.leaf.from);
  if (solid(b) && b.leaf && to > b.leaf.from) to = Math.max(to, b.leaf.to);
  if (a.kind === 'code' && from < a.start) from = a.start;
  if (a.kind === 'fence' && a.first && from > a.line.from) from = firstOf(state, a);
  else if (apart(a) && a.line.number < doc.lines && b.line.number > a.line.number) from = doc.line(a.line.number + 1).from;
  const whole = b.leaf !== null && from <= doc.lineAt(b.leaf.from).from;
  if (b.kind === 'fence' && b.first) to = b.line.from - 1;
  else if (b.kind === 'fence') to = whole ? b.line.to : lastOf(state, b);
  else if (b.line.number > a.line.number && to < b.start && b.kind !== 'table' && b.kind !== 'rule' && b.kind !== 'front') to = b.start;
  return { ...piece, from, to: Math.max(from, to) };
}

/** The first and last places inside code, without its fences. */
function firstOf(state: EditorState, info: LineInfo): number {
  if (!info.leaf) return info.start;
  const line = state.doc.lineAt(info.leaf.from);
  return info.leaf.name === 'FencedCode' && line.number < state.doc.lines ? describe(state, state.doc.line(line.number + 1)).start : info.leaf.from;
}

function lastOf(state: EditorState, info: LineInfo): number {
  if (!info.leaf) return info.line.to;
  const line = state.doc.lineAt(info.leaf.to);
  const closed = info.leaf.name === 'FencedCode' && info.leaf.getChildren('CodeMark').length > 1;
  return closed ? state.doc.line(line.number - 1).to : info.leaf.to;
}

const endOf = (state: EditorState, info: LineInfo) => state.doc.lineAt(info.leaf?.to ?? info.line.to).to;

/** More backticks around code that just got some of its own. */
function longerFence(state: EditorState, info: LineInfo, piece: Piece): Piece[] {
  const [open, close] = info.leaf?.getChildren('CodeMark') ?? [];
  if (info.leaf?.name !== 'FencedCode' || !open || !close) return [];
  const mark = state.sliceDoc(open.from, open.to);
  const char = mark.charAt(0);
  const from = state.doc.lineAt(piece.from);
  const text = state.sliceDoc(from.from, piece.from) + piece.insert + state.sliceDoc(piece.to, state.doc.lineAt(piece.to).to);
  const runs = [...text.matchAll(/^[ >\t]*(`{3,}|~{3,})[ \t]*$/gm)].map((found) => found[1] ?? '').filter((run) => run.startsWith(char) && run.length >= mark.length);
  if (runs.length === 0) return [];
  const more = char.repeat(Math.max(...runs.map((run) => run.length)) + 1 - mark.length);
  return [{ from: open.to, to: open.to, insert: more }, { from: close.to, to: close.to, insert: more }];
}

function settle(tr: Transaction): TransactionSpec | null {
  const { startState: state } = tr;
  const typed = tr.isUserEvent('input.type') || tr.isUserEvent('input.complete');
  const replacing = tr.isUserEvent('input.replace');
  const pieces: Piece[] = [];
  tr.changes.iterChanges((from, to, _a, _b, insert) => pieces.push({ from, to, insert: insert.toString() }));
  if (pieces.some((piece) => piece.insert.includes('\n'))) return null;
  const defined = definedIn(state);
  const look = state.field(pending);
  const { main } = state.selection;
  const alone = pieces.length === 1;
  const all = pieces.map((given): Settled | null => {
    const piece = alone && main.empty && given.from === given.to ? atCursor(state, given, main.head, defined) : onWords(state, given);
    const left = (one: Piece): Settled | null =>
      one.from === given.from && one.to === given.to ? null : { changes: [one], cursor: (set) => set.mapPos(one.from, -1) + one.insert.length, carry: null };
    const asIs = left(piece);
    const a = infoAt(state, piece.from);
    const b = piece.to > a.line.to ? infoAt(state, piece.to) : a;
    const one = flatAt(state, a);
    const start = one?.parts[0]?.from ?? 0;
    const end = one?.parts.at(-1)?.to ?? 0;
    if (state.field(rawLine) === a.line.from && a.line.number === b.line.number) return null;
    if (one && one.text.length > MOST) return asIs;
    if (one && ((piece.from <= end && piece.to <= end) || a.line.number === b.line.number)) {
      const within = (at: number) => Math.min(end, Math.max(start, at));
      const words = { ...piece, from: within(piece.from), to: within(piece.to) };
      if (replacing && unseen(one.text, toFlat(one, words.from), toFlat(one, words.to), defined)) return null;
      return inOne(state, one, words, typed, look, defined) ?? left(words);
    }
    const same = a.line.number === b.line.number || (!one && a.leaf && b.leaf && a.leaf.from === b.leaf.from && a.leaf.name === b.leaf.name);
    if (same) {
      const fence = a.kind === 'code' ? longerFence(state, a, piece) : [];
      return fence.length > 0 ? { changes: [piece, ...fence], cursor: (set) => set.mapPos(piece.from, -1) + piece.insert.length, carry: null } : asIs;
    }
    if (!piece.insert && piece.from === 0 && piece.to === state.doc.length) return null;
    return across(state, one ? { ...piece, from: Math.min(end, Math.max(start, piece.from)) } : piece, a, b, defined);
  });
  if (all.every((one) => one === null)) return null;
  const set = state.changes(all.flatMap((one, i) => one?.changes ?? pieces[i] ?? []));
  const cursors = all.map((one, i) => {
    const at = one?.cursor ? one.cursor(set) : set.mapPos(pieces[i]?.to ?? 0, 1);
    return EditorSelection.cursor(Math.max(0, Math.min(set.newLength, at)));
  });
  const effects: StateEffect<unknown>[] = [...tr.effects];
  const carry = alone ? all[0]?.carry : null;
  if (carry) effects.push(setPending.of(carry));
  if (alone && all[0]?.open) effects.push(setRaw.of(set.apply(state.doc).lineAt(cursors[0]?.head ?? 0).from));
  const event = tr.annotation(Transaction.userEvent);
  return {
    changes: set,
    selection: EditorSelection.create(cursors, Math.min(cursors.length - 1, state.selection.mainIndex)),
    effects,
    annotations: event ? [exact.of(true), Transaction.userEvent.of(event)] : exact.of(true),
    scrollIntoView: tr.scrollIntoView,
  };
}

/** The browser may put a letter on the other side of something hidden. */
function atCursor(state: EditorState, piece: Piece, head: number, defined: Defined): Piece {
  if (piece.from === head) return piece;
  const flat = flatAt(state, infoAt(state, head));
  const start = flat?.parts[0]?.from ?? 0;
  const end = flat?.parts.at(-1)?.to ?? 0;
  if (!flat || flat.text.length > MOST || piece.from < start || piece.from > end) return piece;
  const from = toFlat(flat, Math.min(piece.from, head));
  const to = toFlat(flat, Math.max(piece.from, head));
  return read(flat.text, defined).some((atom) => atom.at >= from && atom.at < to) ? piece : { ...piece, from: head, to: head };
}

const EVENTS = ['input', 'delete', 'move'];

const settling = EditorState.transactionFilter.of((tr) => {
  if (tr.annotation(exact) || tr.annotation(Transaction.remote)) return tr;
  if (tr.docChanged) {
    if (!EVENTS.some((event) => tr.isUserEvent(event))) return tr;
    return settle(tr) ?? tr;
  }
  if (!tr.selection || !tr.isUserEvent('select')) return tr;
  const { startState: state } = tr;
  const next = tr.newSelection;
  const here = state.doc.lineAt(state.selection.main.head);
  if (isOpenBreak(state, here) && (next.main.head < here.from || next.main.head > here.to)) {
    // Nothing was written after the line break, so it goes.
    const set = state.changes(openBreak(state, here));
    const at = set.mapPos(next.main.head, 1);
    const after = state.update({ changes: set, selection: { anchor: at }, annotations: exact.of(true) }).state;
    const selection = next.main.empty ? EditorSelection.single(restingPlace(after, at, next.main.head > here.to ? 1 : -1)) : next.map(set);
    return { changes: set, selection, annotations: [exact.of(true), Transaction.userEvent.of('select')], scrollIntoView: tr.scrollIntoView };
  }
  let moved = false;
  const ranges = next.ranges.map((range) => {
    if (!range.empty) return range;
    const at = restingPlace(state, range.head, range.head >= state.selection.main.head ? 1 : -1);
    const side = lean(state, at) || range.assoc;
    if (at === range.head && side === range.assoc) return range;
    moved = true;
    return EditorSelection.cursor(at, side, range.bidiLevel ?? undefined, range.goalColumn);
  });
  return moved ? [tr, { selection: EditorSelection.create(ranges, next.mainIndex), sequential: true }] : tr;
});

/** Which side of a hidden mark the cursor is drawn on. Only the edges of code
 * can be told apart. */
export function lean(state: EditorState, at: number): -1 | 0 | 1 {
  const flat = flatAt(state, infoAt(state, at));
  if (!flat || flat.text.length > MOST) return 0;
  const here = toFlat(flat, at);
  for (const atom of read(flat.text, definedIn(state))) {
    for (const wrap of atom.wraps) {
      if (wrap.format !== 'code') continue;
      if (here === wrap.to || here === wrap.from - wrap.open.length) return -1;
      if (here === wrap.from || here === wrap.to + wrap.close.length) return 1;
    }
  }
  return 0;
}

/** The line break before this empty line, with the line itself. */
export const openBreak = (state: EditorState, line: Line): { from: number; to: number } => ({ from: state.doc.line(line.number - 1).to - 1, to: line.to });

/** The nearest place someone can type at. */
export function restingPlace(state: EditorState, at: number, way: 1 | -1): number {
  const { doc } = state;
  let info = infoAt(state, at);
  let here = at;
  if (!isOpen(state, info)) {
    const look = (step: 1 | -1) => {
      for (let number = info.line.number + step, tries = 0; number >= 1 && number <= doc.lines && tries < 2000; number += step, tries++) {
        const one = describe(state, doc.line(number));
        if (isOpen(state, one)) return one;
      }
      return null;
    };
    const ahead = look(way);
    const found = ahead ?? look(way === 1 ? -1 : 1);
    if (!found) return at;
    here = found.line.number > info.line.number ? found.start : found.line.to;
    info = found;
  }
  if (here < info.start) here = info.start;
  const flat = flatAt(state, info);
  if (!flat || flat.text.length > MOST) return here;
  const inside = Math.min(here, flat.parts.at(-1)?.to ?? here);
  return toFile(flat, settleCursor(read(flat.text, definedIn(state)), toFlat(flat, inside), flat.text.length));
}

/** Shows the marks of a line while somebody is typing them. "-" is a dash until
 * a space follows it. A line after a break stays open until it has a word. */
const typing = EditorState.transactionExtender.of((tr) => {
  if (!tr.docChanged || !tr.isUserEvent('input.type')) return null;
  const line = tr.newDoc.lineAt(tr.newSelection.main.head);
  const held = !line.text.replace(/[\s>]/g, '') && isOpenBreak(tr.startState, tr.startState.doc.lineAt(tr.startState.selection.main.head));
  const showing = held || BARE_MARK.test(line.text) || /^[\s>]*(?:[-+*]\s+|\d+[.)]\s+)*(?:(?:`{3,}|~{3,})[^`~]*|([-*_])(?:\s*\1){2,}\s*)$/.test(line.text);
  return { effects: setRaw.of(showing ? line.from : null) };
});

/** Closes a fence at once, so that the rest of the page does not turn into code. */

const closing = EditorState.transactionFilter.of((tr) => {
  if (!tr.docChanged || !tr.isUserEvent('input.type')) return tr;
  const { head } = tr.newSelection.main;
  const line = tr.newDoc.lineAt(head);
  const fence = /^([\s>]*(?:[-+*]\s+|\d+[.)]\s+)*)(`{3}|~{3})$/.exec(line.text);
  if (!fence || head !== line.to) return tr;
  const before = infoAt(tr.startState, tr.startState.selection.main.head);
  if (before.kind === 'code' || before.kind === 'fence') return tr;
  const indent = (fence[1] ?? '').replace(/[-+*]|\d+[.)]/g, (mark) => ' '.repeat(mark.length));
  return [tr, { changes: { from: line.to, insert: `\n${indent}${fence[2]}` }, sequential: true }];
});

export const settled: Extension = [pending, rawLine, closing, settling, typing];

/** The looks around the cursor, or on everything selected. */
export function looksAt(state: EditorState): Set<Format> {
  const waiting = state.field(pending, false);
  const { main } = state.selection;
  if (main.empty && waiting) return new Set(waiting.map((wrap) => wrap.format));
  const flat = flatAt(state, infoAt(state, main.from));
  if (!flat || flat.text.length > MOST) return new Set();
  const atoms = read(flat.text, definedIn(state));
  const from = toFlat(flat, main.from);
  if (main.empty) return new Set(wrapsAt(atoms, from).map((wrap) => wrap.format));
  const to = main.to > (flat.parts.at(-1)?.to ?? 0) ? flat.text.length : toFlat(flat, main.to);
  const inside = atoms.filter((atom) => atom.at >= from && atom.at < to && atom.show.trim());
  const all = new Set<Format>(['strong', 'em', 'strike', 'code', 'link', 'html']);
  for (const atom of inside) for (const one of all) if (!atom.wraps.some((wrap) => wrap.format === one)) all.delete(one);
  return inside.length > 0 ? all : new Set();
}
