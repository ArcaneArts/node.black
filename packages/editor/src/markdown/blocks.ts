// What Enter, Backspace, Tab and the toolbar do to paragraphs, headings, lists,
// quotes and code. Each takes the page as it is and returns one change, which is
// also one undo.

import { ChangeSet, type ChangeSpec, EditorSelection, type EditorState, type Line, Transaction, type TransactionSpec } from '@codemirror/state';
import type { SyntaxNode } from '@lezer/common';
import { type Defined, format, join, linkTo, literal, read, shown, split, type Wrap, wrapFor, wrapsAt } from './inline.ts';
import { bodyOf, breaking, columnAt, definedIn, describe, excess, type Flat, flatAt, infoAt, isEmptyParagraph, isOpen, isOpenBreak, type Item, itemWidth, type LineInfo, namesIn, rawLine, sameLead, setRaw, spaces, toFile, toFlat, top, treeTo } from './lines.ts';
import { addressOf } from './outline.ts';
import { exact, guarded, landed, looksAt, openBreak, pending, restingPlace, rewrite, setPending } from './settle.ts';

/** Several changes after each other that end up as one. */
class Draft {
  state: EditorState;
  changes: ChangeSet;
  readonly start: EditorState;
  constructor(state: EditorState) {
    this.start = state;
    this.state = state;
    this.changes = ChangeSet.empty(state.doc.length);
  }
  apply(changes: ChangeSpec, cursor?: number): this {
    const set = this.state.changes(changes);
    this.changes = this.changes.compose(set);
    this.state = this.state.update({ changes: set, ...(cursor === undefined ? {} : { selection: { anchor: cursor } }), annotations: exact.of(true) }).state;
    return this;
  }
  /** Removes what is selected, the way deleting it would. */
  clear(): this {
    const { main } = this.state.selection;
    if (main.empty) return this;
    const tr = this.state.update({ changes: { from: main.from, to: main.to }, selection: { anchor: main.from }, userEvent: 'delete.selection' });
    this.changes = this.changes.compose(tr.changes);
    this.state = tr.state;
    return this;
  }
  get head(): number {
    return this.state.selection.main.head;
  }
  done(event: string): TransactionSpec {
    return {
      changes: this.changes,
      selection: EditorSelection.single(this.state.selection.main.anchor, this.state.selection.main.head),
      annotations: [exact.of(true), Transaction.userEvent.of(event)],
      scrollIntoView: true,
    };
  }
}

const flatStart = (flat: Flat) => flat.parts[0]?.from ?? 0;
const flatEnd = (flat: Flat) => flat.parts.at(-1)?.to ?? 0;

const gapOf = (lead: string) => lead.trimEnd();

/** The start of another item after this one. */
function nextLead(state: EditorState, item: Item): string {
  const line = state.doc.lineAt(item.mark.from);
  const info = describe(state, line);
  const lead = sameLead(state, { ...info, leaf: null });
  const at = item.mark.from - line.from;
  const mark = nextMark(state, item);
  const width = item.mark.to - item.mark.from;
  const after = lead.slice(at + width) || ' ';
  return `${lead.slice(0, at)}${mark}${after}${info.task ? '[ ] ' : ''}`;
}

function nextMark(state: EditorState, item: Item): string {
  const text = state.sliceDoc(item.mark.from, item.mark.to);
  if (!item.ordered) return text;
  const number = Number.parseInt(text, 10);
  return `${countsUp(state, item.node.parent) ? number + 1 : number}${text.slice(-1)}`;
}

/** Whether a list is written 1, 2, 3 and not 1, 1, 1. */
function countsUp(state: EditorState, list: SyntaxNode | null): boolean {
  const [a, b] = numbersOf(state, list);
  return a === undefined || b === undefined || a !== b;
}

const marksOf = (list: SyntaxNode | null) => list?.getChildren('ListItem').flatMap((item) => item.getChild('ListMark') ?? []) ?? [];
const numbersOf = (state: EditorState, list: SyntaxNode | null) => marksOf(list).map((mark) => Number.parseInt(state.sliceDoc(mark.from, mark.to), 10));
const isInOrder = (numbers: number[]) => numbers.every((number, i) => i === 0 || number === (numbers[0] ?? 0) + i);

/** Whether there are blank lines between the items of this list. */
function isLoose(state: EditorState, item: SyntaxNode): boolean {
  const gap = (a: SyntaxNode | null, b: SyntaxNode | null) => (a && b ? state.doc.lineAt(b.from).number - state.doc.lineAt(a.to).number > 1 : null);
  return gap(item.prevSibling, item) ?? gap(item, item.nextSibling) ?? false;
}

/** Counts the items of the list at this place again, if they were in order. */
function renumber(draft: Draft, at: number): void {
  for (let depth = 0; ; depth++) {
    const { state } = draft;
    const lists: SyntaxNode[] = [];
    for (let node: SyntaxNode | null = treeTo(state, state.doc.length).resolve(at, 1); node; node = node.parent) if (node.name === 'OrderedList') lists.push(node);
    const list = lists[depth];
    if (!list) return;
    const numbers = numbersOf(state, list);
    if (isInOrder(numbers) || !countsUp(state, list)) continue;
    const first = numbers[0] ?? 1;
    const changes: ChangeSpec[] = [];
    marksOf(list).forEach((mark, i) => {
      const number = String(first + i);
      const old = state.sliceDoc(mark.from, mark.to - 1);
      if (old === number) return;
      changes.push({ from: mark.from, to: mark.to - 1, insert: number });
      const item = mark.parent;
      if (item && old.length !== number.length) changes.push(...shifted(state, item, number.length - old.length, false));
    });
    draft.apply(changes);
  }
}

/** Every line of an item moved left or right. */
function shifted(state: EditorState, item: SyntaxNode, by: number, withFirst: boolean): { from: number; to: number; insert: string }[] {
  const { doc } = state;
  let quotes = 0;
  for (let node: SyntaxNode | null = item.parent; node; node = node.parent) if (node.name === 'Blockquote') quotes += 1;
  const first = doc.lineAt(item.from).number;
  const last = doc.lineAt(item.to).number;
  const out: { from: number; to: number; insert: string }[] = [];
  for (let number = withFirst ? first : first + 1; number <= last; number++) {
    const line = doc.line(number);
    let at = 0;
    for (let i = 0; i < quotes; i++) {
      const mark = /^[ \t]*> ?/.exec(line.text.slice(at));
      if (mark) at += mark[0].length;
    }
    const rest = line.text.slice(at);
    if (!rest.trim()) continue;
    const room = rest.length - rest.trimStart().length;
    if (by >= 0) {
      if (room > 0 || number === first) out.push({ from: line.from + at, to: line.from + at, insert: spaces(by) });
      continue;
    }
    const wide = columnAt(rest, room);
    const left = Math.max(0, wide + by);
    if (room === 0) continue;
    // Tabs become spaces only where they have to.
    let cut = 0;
    while (cut < room && columnAt(rest, cut) < -by) cut++;
    out.push({ from: line.from + at, to: line.from + at + cut, insert: spaces(left - (wide - columnAt(rest, cut))) });
  }
  return out;
}

/** Markdown lets an empty item, or one that does not count from 1, follow words
 * only after a blank line. */
function standing(draft: Draft, at: number): void {
  const { state } = draft;
  const line = state.doc.lineAt(at);
  if (line.number === 1 || !/^[\s>]*(?:[-+*]|\d{1,9}[.)])(?:\s|$)/.test(line.text)) return;
  const info = describe(state, line);
  if (info.items.some((item) => item.starts)) return;
  const gap = `${/^[\s>]*/.exec(line.text)?.[0].trimEnd() ?? ''}\n`;
  draft.apply({ from: line.from, insert: gap });
  if (draft.head <= line.from) draft.apply([], draft.head + gap.length);
}

const wasInOrder = (state: EditorState, item: Item | undefined) => !item?.ordered || isInOrder(numbersOf(state, item.node.parent));

/** Enter. */
export function enter(state: EditorState): TransactionSpec | null {
  if (state.readOnly) return null;
  const draft = new Draft(state).clear();
  const now = draft.state.doc.lineAt(draft.head);
  if (isOpenBreak(draft.state, now)) draft.apply(openBreak(draft.state, now));
  const { head } = draft;
  const info = infoAt(draft.state, head);
  const raw = draft.state.field(rawLine, false) === info.line.from;
  if (info.kind === 'fence' && raw) {
    // "```js" is finished, so the cursor goes into the code.
    const lead = sameLead(draft.state, info);
    return draft.apply({ from: info.line.to, insert: `\n${lead}` }, info.line.to + 1 + lead.length).done('input');
  }
  if (info.kind === 'rule' && raw) return below(draft, info, '').done('input');
  if (info.kind === 'code' || info.kind === 'raw' || info.kind === 'front') {
    const before = info.line.text.slice(0, head - info.line.from);
    const indent = /^[\s>]*/.exec(before)?.[0] ?? '';
    return draft.apply({ from: head, insert: `\n${indent}` }, head + 1 + indent.length).done('input');
  }
  const flat = flatAt(draft.state, info);
  if (!flat) return null;
  const table = info.kind === 'words' && info.items.length === 0 && info.quotes === 0 ? tableFrom(flat.text) : null;
  if (table && head === flatEnd(flat)) return draft.apply({ from: flatStart(flat), to: flatEnd(flat), insert: table }, flatStart(flat) + table.lastIndexOf('\n') + 3).done('input');

  const first = top(draft.state, info);
  const item = first.items.at(-1);
  const at = toFlat(flat, head);
  const empty = flat.text.trim() === '';
  if (item && (item.starts || info.kind === 'blank')) {
    if (empty && item.starts) return leaveItem(draft, first, item).done('input');
    if (item.starts) {
      const ordered = wasInOrder(draft.state, item);
      const lead = nextLead(draft.state, item);
      const gap = isLoose(draft.state, item.node) ? `${gapOf(leadBefore(draft.state, item))}\n` : '';
      if (at === 0) {
        // A new item above. This one keeps its words, its box and what is under it.
        const own = first.line.text.slice(0, item.mark.to - first.line.from) + (/^\s+/.exec(lead.slice(leadBefore(draft.state, item).length + 1))?.[0] ?? ' ');
        const above = `${own.trimEnd()} ${first.task ? '[ ] ' : ''}\n${gap}`;
        const keep = first.items.some((one) => one !== item && one.starts) ? null : above;
        if (keep !== null) {
          draft.apply({ from: first.line.from, insert: keep }, head + keep.length);
          standing(draft, first.line.from);
          if (ordered) renumber(draft, draft.head);
          return draft.done('input');
        }
      }
      divide(draft, flat, at, `\n${gap}${lead}`);
      if (ordered) renumber(draft, draft.head);
      return draft.done('input');
    }
  }
  if (empty && info.quotes > 0 && info.kind === 'blank') return leaveQuote(draft, info).done('input');
  if (draft.state.facet(breaking)) return newLine(draft, flat, first).done('input');
  const lead = sameLead(draft.state, first);
  const gap = `\n${gapOf(lead)}\n${lead}`;
  if (first.kind === 'heading') {
    const mark = first.leaf?.name.startsWith('ATX') ? `${'#'.repeat(first.level)} ` : '';
    if (at === 0 && !empty && !item?.starts) return above(draft, first, lead).done('input');
    const [, right] = split(flat.text, at, definedIn(draft.state));
    if (right.trim() === '') return below(draft, first, '').done('input');
    return divideHeading(draft, flat, at, first, gap, mark).done('input');
  }
  if (at === 0 && !empty && !first.footnote) return above(draft, first, lead).done('input');
  divide(draft, flat, at, gap);
  return draft.done('input');
}

/** One new line, in a message. */
function newLine(draft: Draft, flat: Flat, info: LineInfo): Draft {
  const { head } = draft;
  const between = `\n${sameLead(draft.state, info)}`;
  const at = toFlat(flat, head);
  const atoms = read(flat.text, definedIn(draft.state));
  // Next to a line break there is nothing to cut in two.
  const before = atoms.some((atom) => atom.at + atom.src.length <= at && atom.kind !== 'soft') && flat.text[at - 1] !== '\n';
  const after = atoms.some((atom) => atom.at >= at) && flat.text[at] !== '\n';
  if (before && after) divide(draft, flat, at, between);
  else if (before) draft.apply({ from: flatEnd(flat), insert: between }, flatEnd(flat) + between.length);
  else draft.apply({ from: head, insert: between }, head + between.length);
  return draft;
}

/** An empty paragraph over a block. The cursor stays with the words. */
function above(draft: Draft, info: LineInfo, lead: string): Draft {
  const insert = `${lead}\n${gapOf(lead)}\n`;
  return draft.apply({ from: info.line.from, insert }, draft.head + insert.length);
}

/** The part of a line before the mark of this item. */
function leadBefore(state: EditorState, item: Item): string {
  const line = state.doc.lineAt(item.mark.from);
  return sameLead(state, { ...describe(state, line), leaf: null }).slice(0, item.mark.from - line.from);
}

/** Puts something between two halves of a paragraph, each with its own marks. */
function divide(draft: Draft, flat: Flat, at: number, between: string): void {
  const [left, right] = split(flat.text, at, definedIn(draft.state));
  const a: Pick<Flat, 'text' | 'parts'> = { text: flat.text.slice(0, at), parts: flat.parts.filter((part) => part.at <= at).map((part) => ({ ...part, to: Math.min(part.to, part.from + at - part.at) })) };
  const b: Pick<Flat, 'text' | 'parts'> = {
    text: flat.text.slice(at),
    parts: flat.parts.filter((part) => part.at + part.to - part.from >= at).map((part) => ({ at: Math.max(0, part.at - at), from: Math.max(part.from, part.from + at - part.at), to: part.to })),
  };
  const place = toFile(flat, at);
  // The second half first, so that places in the first one stay the same.
  draft.apply(rewrite(b, guarded(right.replace(/^(?:\\?\n|\s)+/, ''))).map((one) => ({ from: Math.max(place, one.from), to: Math.max(place, one.to), insert: one.insert })));
  draft.apply({ from: place, insert: between }, place + between.length);
  draft.apply(rewrite(a, left.replace(/(?:\\\n|\s)+$/, '')));
  draft.apply([], restingPlace(draft.state, draft.head, 1));
}

/** A heading cut in two, both of them headings. */
function divideHeading(draft: Draft, flat: Flat, at: number, first: LineInfo, gap: string, mark: string): Draft {
  const [left, right] = split(flat.text, at, definedIn(draft.state));
  const end = draft.state.doc.lineAt(first.leaf?.to ?? first.line.to).to;
  const insert = `${gap}${mark}`;
  const set = draft.state.changes([...rewrite(flat, left.trimEnd()), { from: end, insert: `${insert}${right.trim().replace(/\s*\n/g, ' ')}` }]);
  return draft.apply(set, set.mapPos(end, -1) + insert.length);
}

/** A new empty paragraph under a block, in the same quote or list. */
function below(draft: Draft, info: LineInfo, text: string): Draft {
  const { state } = draft;
  const first = top(state, info);
  const lead = sameLead(state, first);
  const last = state.doc.lineAt(info.leaf?.to ?? info.line.to);
  const insert = `\n${gapOf(lead)}\n${lead}${text}`;
  const next = last.number < state.doc.lines ? state.doc.line(last.number + 1) : null;
  const after = next && next.text.replace(/[\s>]/g, '') !== '' ? `\n${gapOf(lead)}` : '';
  return draft.apply({ from: last.to, insert: insert + after }, last.to + insert.length);
}

/** An empty item stops being one. */
function leaveItem(draft: Draft, info: LineInfo, item: Item): Draft {
  if (info.items.length > 1) return outdented(draft, item);
  const lead = leadBefore(draft.state, item);
  return bare(draft, info.line, lead, '');
}

/** Replaces a line with a paragraph of its own, blank lines around it. */
function bare(draft: Draft, line: Line, lead: string, words: string, to = line.to): Draft {
  const { doc } = draft.state;
  const blank = (number: number) => number < 1 || number > doc.lines || doc.line(number).text.replace(/[\s>]/g, '') === '';
  const before = blank(line.number - 1) ? '' : `${gapOf(lead)}\n`;
  const last = doc.lineAt(to);
  const after = blank(last.number + 1) ? '' : `\n${gapOf(lead)}`;
  return draft.apply({ from: line.from, to, insert: `${before}${lead}${words}${after}` }, line.from + before.length + lead.length);
}

function leaveQuote(draft: Draft, info: LineInfo): Draft {
  const { line } = info;
  const lead = line.text.replace(/>[ \t]?(?=[^>]*$)/, '').replace(/^[ \t]+$/, '');
  const above = line.number > 1 ? draft.state.doc.line(line.number - 1) : null;
  // The ">" that kept it apart from the words above goes with it.
  if (above && describe(draft.state, above).quotes > 0 && describe(draft.state, above).kind !== 'blank') return draft.apply({ from: line.from, to: line.to, insert: `${gapOf(lead)}\n${lead}` }, line.from + gapOf(lead).length + 1 + lead.length);
  if (above && describe(draft.state, above).kind === 'blank') return draft.apply({ from: above.from, to: line.to, insert: `${gapOf(lead)}\n${lead}` }, above.from + gapOf(lead).length + 1 + lead.length);
  return draft.apply({ from: line.from, to: line.to, insert: lead }, line.from + lead.length);
}

/** Shift and Enter: a new line in the same paragraph. */
export function softBreak(state: EditorState): TransactionSpec | null {
  if (state.readOnly) return null;
  const draft = new Draft(state).clear();
  const info = infoAt(draft.state, draft.head);
  const flat = info.kind === 'words' ? flatAt(draft.state, info) : null;
  if (flat && state.facet(breaking)) return newLine(draft, flat, info).done('input');
  const open = isOpenBreak(draft.state, info.line);
  if (!flat || (!open && !flat.text.trim())) return enter(state);
  const lead = sameLead(draft.state, info);
  const atoms = read(flat.text, definedIn(draft.state));
  const at = toFlat(flat, draft.head);
  if (open || !atoms.some((atom) => atom.at >= at && atom.show.trim())) {
    // Kept open until there is a word on the new line.
    const from = flatEnd(flat);
    draft.apply({ from, insert: `\\\n${lead}` }, from + 2 + lead.length);
    return { ...draft.done('input'), effects: setRaw.of(from + 2) };
  }
  if (!atoms.some((atom) => atom.at + atom.src.length <= at)) return enter(state);
  divide(draft, flat, at, `\\\n${lead}`);
  return draft.done('input');
}

/** Backspace at the start of a block. Null when there is something before the
 * cursor to delete the ordinary way. */
export function backspace(state: EditorState): TransactionSpec | null {
  const { main } = state.selection;
  if (!main.empty || state.readOnly) return null;
  const info = infoAt(state, main.head);
  if (isOpenBreak(state, info.line)) return new Draft(state).apply(openBreak(state, info.line)).done('delete.backward');
  if (info.kind === 'code' || info.kind === 'raw') return state.doc.lineAt(main.head).number === firstLineOf(state, info) && main.head <= info.start ? leaveCode(state, info) : null;
  const flat = flatAt(state, info);
  if (!flat) return null;
  const at = toFlat(flat, main.head);
  if (at > 0 && read(flat.text, definedIn(state)).some((atom) => atom.at + atom.src.length <= at)) return null;
  // The line above is in the same paragraph, so only the break between them goes.
  if (info.leaf && !info.first && state.facet(breaking)) return { changes: { from: state.doc.line(info.line.number - 1).to, to: flatStart(flat) }, selection: { anchor: state.doc.line(info.line.number - 1).to }, userEvent: 'delete.backward', scrollIntoView: true };
  const draft = new Draft(state);
  const first = top(state, info);
  const item = first.items.at(-1);
  if (item?.starts) {
    if (first.items.length > 1) return outdented(draft, item).done('delete.backward');
    return unlisted(draft, first).done('delete.backward');
  }
  if (first.kind === 'heading') return plainer(draft, first).done('delete.backward');
  if (first.footnote) {
    if (flat.text.trim()) return { selection: state.selection };
    return draft.apply({ from: first.line.from, to: first.line.to }).done('delete.backward');
  }
  if (first.quotes > 0 && (first.line.number === 1 || describe(state, state.doc.line(first.line.number - 1)).quotes < first.quotes)) return unquoted(draft, first).done('delete.backward');
  if (info.kind === 'blank' && info.quotes > 0) return leaveQuote(draft, info).done('delete.backward');
  return joinedUp(draft, first)?.done('delete.backward') ?? null;
}

const firstLineOf = (state: EditorState, info: LineInfo) => (info.leaf ? state.doc.lineAt(info.leaf.from).number + (info.leaf.name === 'FencedCode' ? 1 : 0) : info.line.number);

/** Empty code goes away. Code with something in it stays. */
function leaveCode(state: EditorState, info: LineInfo): TransactionSpec | null {
  if (!info.leaf) return null;
  const code = info.leaf.getChildren('CodeText').map((node) => state.sliceDoc(node.from, node.to)).join('');
  if (code.trim() || info.leaf.name !== 'FencedCode') return code.trim() ? { selection: state.selection } : null;
  const first = describe(state, state.doc.lineAt(info.leaf.from));
  const lead = sameLead(state, first);
  return new Draft(state).apply({ from: first.line.from, to: state.doc.lineAt(info.leaf.to).to, insert: lead }, first.line.from + lead.length).done('delete.backward');
}

/** Joins a paragraph with the block above it. */
function joinedUp(draft: Draft, info: LineInfo): Draft | null {
  const { state } = draft;
  const { doc } = state;
  const { number } = info.line;
  let above: LineInfo | null = null;
  for (let i = number - 1; i >= 1; i--) {
    const one = describe(state, doc.line(i));
    if (one.kind === 'blank' && !isEmptyParagraph(state, one)) continue;
    above = one;
    break;
  }
  if (!above) {
    // Nothing above but blank lines, if that.
    return number > 1 && info.line.from > 0 ? draft.apply({ from: 0, to: info.line.from }) : null;
  }
  const empty = info.kind === 'blank' || flatAt(state, info)?.text.trim() === '';
  if (above.kind === 'blank') {
    // An empty paragraph above goes, and this one stays as it is.
    return draft.apply({ from: above.line.from, to: info.line.from });
  }
  const last = above.kind === 'words' || above.kind === 'heading' || above.kind === 'under';
  if (!last) {
    if (above.kind === 'rule') return draft.apply({ from: above.line.from, to: info.line.from });
    // Words cannot go into code or a table this way, but the cursor can.
    if (!empty) return draft.apply([], above.kind === 'fence' ? restingPlace(state, above.line.from, -1) : draft.head);
    // Only the empty paragraph goes. The cursor ends up in the code above.
    draft.apply({ from: above.line.to, to: info.line.to });
    return draft.apply([], restingPlace(draft.state, above.line.to, -1));
  }
  const target = above.kind === 'under' ? describe(state, doc.line(above.line.number - 1)) : above;
  const upper = flatAt(state, target);
  if (!upper) return null;
  const end = flatEnd(upper);
  if (empty) return draft.apply({ from: doc.lineAt(above.leaf?.to ?? above.line.to).to, to: info.line.to }, end);
  const tr = state.update({ changes: { from: end, to: info.start }, selection: { anchor: end }, userEvent: 'delete.backward' });
  draft.changes = tr.changes;
  draft.state = tr.state;
  return draft;
}

/** Delete at the end of a block, which brings the next one up. */
export function deleteForward(state: EditorState): TransactionSpec | null {
  const { main } = state.selection;
  if (!main.empty || state.readOnly) return null;
  const info = infoAt(state, main.head);
  const flat = flatAt(state, info);
  if (!flat) return null;
  const at = toFlat(flat, main.head);
  if (read(flat.text, definedIn(state)).some((atom) => atom.at >= at)) return null;
  const { doc } = state;
  const last = doc.lineAt(info.leaf?.to ?? info.line.to);
  if (info.leaf && state.facet(breaking) && doc.lineAt(flatEnd(flat)).number < last.number) return { changes: { from: main.head, to: describe(state, doc.line(doc.lineAt(flatEnd(flat)).number + 1)).start }, userEvent: 'delete.forward', scrollIntoView: true };
  for (let number = last.number + 1; number <= doc.lines; number++) {
    const next = describe(state, doc.line(number));
    if (next.kind === 'blank' && !isEmptyParagraph(state, next)) continue;
    const draft = new Draft(state);
    if (info.kind === 'blank') return draft.apply({ from: info.line.from, to: next.line.from }, Math.max(info.line.from, next.start - (next.line.from - info.line.from))).done('delete.forward');
    if (next.kind === 'blank') return draft.apply({ from: last.to, to: next.line.to }).done('delete.forward');
    if (next.kind === 'rule') return draft.apply({ from: last.to, to: next.line.to }).done('delete.forward');
    if (next.kind !== 'words' && next.kind !== 'heading') return { selection: state.selection };
    const tr = state.update({ changes: { from: main.head, to: next.start }, selection: { anchor: main.head }, userEvent: 'delete.forward' });
    draft.changes = tr.changes;
    draft.state = tr.state;
    return draft.done('delete.forward');
  }
  return { selection: state.selection };
}

/** The place one letter or one word away, counted in what someone sees. Null
 * when there is nothing to delete. */
export function nearby(state: EditorState, at: number, forward: boolean, word: boolean): number | null {
  const info = infoAt(state, at);
  const flat = flatAt(state, info);
  if (!flat) {
    // From one line of code to the next, past what the lines start with.
    const { line } = info;
    if (info.kind !== 'code' && info.kind !== 'raw') return null;
    const other = line.number + (forward ? 1 : -1);
    if (forward ? at === line.to : at <= info.start) {
      const next = other >= 1 && other <= state.doc.lines ? describe(state, state.doc.line(other)) : null;
      return next?.kind !== info.kind ? null : forward ? next.start : next.line.to;
    }
    const text = forward ? line.text.slice(at - line.from) : line.text.slice(info.start - line.from, at - line.from);
    const parts = [...new Intl.Segmenter(undefined, { granularity: word ? 'word' : 'grapheme' }).segment(text.slice(forward ? 0 : -200, forward ? 200 : undefined))];
    const part = (forward ? parts[0] : parts.at(-1))?.segment.length ?? 1;
    return forward ? at + part : at - part;
  }
  const atoms = read(flat.text, definedIn(state));
  const here = toFlat(flat, at);
  const list = forward ? atoms.filter((atom) => atom.at >= here) : atoms.filter((atom) => atom.at + atom.src.length <= here).reverse();
  if (list.length === 0) return null;
  let take = 0;
  if (word) {
    const kind = (show: string) => (/^\s$/.test(show) ? 'space' : /^[\p{L}\p{N}_'’]$/u.test(show) ? 'word' : 'other');
    while (list[take] && kind(list[take]?.show ?? '') === 'space') take++;
    const want = kind(list[take]?.show ?? '');
    while (list[take] && kind(list[take]?.show ?? '') === want) take++;
  } else {
    // What looks like one letter may be several, such as a flag or an accent.
    const near = list.slice(0, 24);
    const text = shown(forward ? near : near.toReversed());
    const parts = [...new Intl.Segmenter().segment(text)];
    const part = (forward ? parts[0] : parts.at(-1))?.segment ?? '';
    for (let length = 0; length < part.length && list[take]; take++) length += list[take]?.show.length ?? 1;
  }
  const last = list[Math.max(0, take - 1)];
  if (!last) return null;
  return toFile(flat, forward ? last.at + last.src.length : last.at);
}

/** Tab and Shift Tab on list items. */
export function indent(state: EditorState, way: 1 | -1): TransactionSpec | null {
  if (state.readOnly) return null;
  const draft = new Draft(state);
  const { main } = state.selection;
  const marks: number[] = [];
  let until = -1;
  for (let line = state.doc.lineAt(main.from); ; line = state.doc.line(line.number + 1)) {
    const item = describe(state, line).items.at(-1);
    if (item && item.mark.from > until && (item.starts || marks.length === 0)) {
      marks.push(item.mark.from);
      until = item.node.to;
    }
    if (line.to >= main.to || line.number === state.doc.lines) break;
  }
  if (marks.length === 0) return null;
  const anchor = main.anchor;
  const head = main.head;
  const all = way === 1 ? marks : marks.toReversed();
  for (const mark of all) {
    const at = draft.changes.mapPos(mark, 1);
    const item = describe(draft.state, draft.state.doc.lineAt(at)).items.find((one) => one.mark.from === at);
    if (!item) continue;
    if (way === 1) indented(draft, item);
    else outdented(draft, item);
  }
  const spec = draft.done(way === 1 ? 'input.indent' : 'delete.dedent');
  return { ...spec, selection: EditorSelection.single(draft.changes.mapPos(anchor, 1), draft.changes.mapPos(head, 1)) };
}

function indented(draft: Draft, item: Item): void {
  const { state } = draft;
  const before = item.node.prevSibling;
  const mark = before?.getChild('ListMark');
  if (!before || !mark) return;
  const line = state.doc.lineAt(item.mark.from);
  const column = columnAt(line.text, item.mark.from - line.from);
  const inner = before.lastChild && /List$/.test(before.lastChild.name) ? before.lastChild : null;
  const last = marksOf(inner).at(-1);
  const markLine = state.doc.lineAt(mark.from);
  let goal = columnAt(markLine.text, mark.from - markLine.from) + itemWidth(state, mark);
  let next = item.ordered ? `1${state.sliceDoc(item.mark.to - 1, item.mark.to)}` : state.sliceDoc(item.mark.from, item.mark.to);
  if (last) {
    const lastLine = state.doc.lineAt(last.from);
    goal = columnAt(lastLine.text, last.from - lastLine.from);
    next = nextMark(state, { node: last.parent ?? item.node, mark: last, ordered: inner?.name === 'OrderedList', starts: true });
  }
  const grow = next.length - (item.mark.to - item.mark.from);
  const changes = shifted(state, item.node, goal - column, true).map((one, i) => (i === 0 ? one : { ...one, insert: one.insert + spaces(grow) }));
  const at = item.mark.from;
  draft.apply([...changes, { from: at, to: item.mark.to, insert: next }]);
  renumber(draft, draft.changes.mapPos(draft.start.doc.length === 0 ? 0 : at, 1));
  const after = before.nextSibling;
  if (after) renumber(draft, Math.min(draft.state.doc.length, before.from));
}

/** One level further out, in the list that holds this one. */
function outdented(draft: Draft, item: Item): Draft {
  const { state } = draft;
  const outer = item.node.parent?.parent;
  const outerMark = outer?.name === 'ListItem' ? outer.getChild('ListMark') : null;
  const line = state.doc.lineAt(item.mark.from);
  if (!outer || !outerMark) return unlisted(draft, describe(state, line));
  const outerLine = state.doc.lineAt(outerMark.from);
  const column = columnAt(line.text, item.mark.from - line.from);
  const goal = columnAt(outerLine.text, outerMark.from - outerLine.from);
  const next = nextMark(state, { node: outer, mark: outerMark, ordered: outer.parent?.name === 'OrderedList', starts: true });
  const wide = itemWidth(state, item.mark);
  const grow = next.length - (item.mark.to - item.mark.from);
  const [own] = shifted(state, item.node, goal - column, true);
  const lines = shifted(state, item.node, goal - column + grow, false);
  const changes: ChangeSpec[] = [...(own ? [own] : []), ...lines, { from: item.mark.from, to: item.mark.to, insert: next }];
  // What came after it in the same list is now inside it, and counts from there.
  const inner = goal + wide + grow;
  const inside = item.node.lastChild?.name === 'OrderedList' ? marksOf(item.node.lastChild).length : 0;
  let count = inside;
  for (let after = item.node.nextSibling; after; after = after.nextSibling) {
    if (after.name !== 'ListItem') continue;
    changes.push(...shifted(state, after, inner - column, true));
    const mark = after.getChild('ListMark');
    if (item.ordered && mark) changes.push({ from: mark.from, to: mark.to - 1, insert: String(++count) });
  }
  const cursor = draft.head;
  const set = state.changes(changes);
  draft.apply(set, set.mapPos(cursor, 1));
  standing(draft, set.mapPos(item.mark.from, 1));
  const after = item.node.nextSibling?.getChild('ListMark');
  if (after) standing(draft, Math.min(draft.state.doc.length, set.mapPos(after.from, 1)));
  renumber(draft, draft.state.doc.lineAt(draft.head).to);
  return draft;
}

/** An item becomes a paragraph, and the list around it splits. */
function unlisted(draft: Draft, info: LineInfo): Draft {
  const { state } = draft;
  const item = info.items.findLast((one) => one.starts);
  if (!item) return draft;
  const lead = leadBefore(state, item);
  const cursor = draft.head;
  const flat = flatAt(state, info);
  const words = info.leaf ? state.sliceDoc(info.kind === 'heading' ? (info.leaf.from ?? info.start) : info.start, info.line.to) : '';
  const wide = itemWidth(state, item.mark);
  const under = shifted(state, item.node, -wide, false);
  const { doc } = state;
  const blank = (number: number) => number < 1 || number > doc.lines || doc.line(number).text.replace(/[\s>]/g, '') === '';
  const before = blank(info.line.number - 1) ? '' : `${gapOf(lead)}\n`;
  const leafEnd = doc.lineAt(flat ? flatEnd(flat) : (info.leaf?.to ?? info.line.to));
  const after = blank(leafEnd.number + 1) ? [] : [{ from: leafEnd.to, insert: `\n${gapOf(lead)}` }];
  const start = info.kind === 'heading' && info.leaf ? info.leaf.from : info.start;
  const safe = info.kind === 'words' ? guarded(words) : words;
  // "2." after the last word of what was inside would be part of that word's line.
  const end = doc.lineAt(item.node.to);
  const apart = item.ordered && end.number > leafEnd.number && !blank(end.number + 1) ? [{ from: end.to, insert: `\n${gapOf(lead)}` }] : [];
  const set = state.changes([{ from: info.line.from, to: start, insert: before + lead + safe.slice(0, safe.length - words.length) }, ...under, ...after, ...apart]);
  return draft.apply(set, Math.min(set.newLength, set.mapPos(Math.max(cursor, start), 1)));
}

/** A heading becomes a paragraph. */
function plainer(draft: Draft, info: LineInfo): Draft {
  const { state } = draft;
  const flat = flatAt(state, info);
  if (!info.leaf || !flat) return draft;
  const { doc } = state;
  const last = doc.lineAt(info.leaf.to);
  const setext = info.leaf.name.startsWith('Setext');
  const lead = gapOf(sameLead(state, info));
  const blank = (number: number) => number < 1 || number > doc.lines || doc.line(number).text.replace(/[\s>]/g, '') === '';
  const before = blank(info.line.number - 1) || info.items.some((item) => item.starts) ? '' : `${lead}\n`;
  const after = blank(last.number + 1) ? '' : `\n${lead}`;
  const text = state.sliceDoc(flatStart(flat), info.line.to);
  const safe = guarded(text.split('\n')[0] ?? '');
  const extra = safe.slice(0, safe.length - (text.split('\n')[0] ?? '').length);
  const set = state.changes([
    { from: info.line.from, insert: before },
    { from: setext ? info.start : info.leaf.from, to: info.start, insert: extra },
    { from: flatEnd(flat), to: last.to, insert: after },
  ]);
  return draft.apply(set, set.mapPos(Math.max(draft.head, info.start), 1));
}

/** One level of quote less for the block it is in. */
function unquoted(draft: Draft, info: LineInfo): Draft {
  const { state } = draft;
  const last = state.doc.lineAt(info.leaf?.to ?? info.line.to);
  const changes: ChangeSpec[] = [];
  for (let number = info.line.number; number <= last.number; number++) {
    const line = state.doc.line(number);
    const mark = /^([ \t]*(?:>[ \t]?)*?)(>[ \t]?)(?=[^>]*$|[^\s>])/.exec(line.text);
    if (mark) changes.push({ from: line.from + (mark[1] ?? '').length, to: line.from + mark[0].length });
  }
  const next = last.number < state.doc.lines ? state.doc.line(last.number + 1) : null;
  if (next && next.text.includes('>')) {
    // The rest of the quote stays one.
    if (/^[\s>]*$/.test(next.text)) changes.push({ from: next.from, to: next.to });
    else changes.push({ from: last.to, insert: '\n' });
  }
  const above = info.line.number > 1 ? state.doc.line(info.line.number - 1) : null;
  if (above?.text.trim()) changes.push({ from: info.line.from, insert: '\n' });
  const set = state.changes(changes);
  return draft.apply(set, set.mapPos(draft.head, 1));
}

export type ListKind = 'bullet' | 'number' | 'task';

/** The paragraphs, headings and items the selection touches, top to bottom. */
export function chosen(state: EditorState): LineInfo[] {
  const { main } = state.selection;
  const out: LineInfo[] = [];
  const last = state.doc.lineAt(main.to);
  for (let number = state.doc.lineAt(main.from).number; number <= last.number; number++) {
    const info = describe(state, state.doc.line(number));
    const words = info.kind === 'words' || info.kind === 'heading';
    if (words && state.facet(breaking)) {
      const flat = flatAt(state, info);
      if (flat && flatEnd(flat) >= info.line.from && !out.some((one) => one.line.from >= flatStart(flat))) out.push(info);
      continue;
    }
    if (info.leaf && words && !info.first && out.length > 0) continue;
    if (words) out.push(top(state, info));
    else if (info.kind === 'blank' && isEmptyParagraph(state, info) && main.empty) out.push(info);
  }
  return out;
}

const listKind = (info: LineInfo): ListKind | null => {
  const item = info.items.at(-1);
  if (!item?.starts) return null;
  return info.task ? 'task' : item.ordered ? 'number' : 'bullet';
};

/** What the toolbar shows as on. */
export function blockAt(state: EditorState): { heading: number; list: ListKind | null; quote: boolean; code: boolean } {
  const info = infoAt(state, state.selection.main.head);
  const first = top(state, info);
  return { heading: info.kind === 'heading' ? info.level : 0, list: listKind(first), quote: info.quotes > 0, code: info.kind === 'code' };
}

function overAll(state: EditorState, event: string, each: (draft: Draft, info: LineInfo, i: number) => void): TransactionSpec | null {
  const all = chosen(state);
  if (state.readOnly || all.length === 0) return null;
  const spare = all.length === 1 && all[0] ? excess(state, all[0]) : null;
  const draft = new Draft(state);
  if (spare) draft.apply({ ...spare });
  const { anchor, head } = state.selection.main;
  const marks = all.map((info) => info.line.from);
  // From the bottom up, so that what is above has not moved yet.
  for (let i = marks.length - 1; i >= 0; i--) {
    const at = marks[i] ?? 0;
    each(draft, describe(draft.state, draft.state.doc.lineAt(at)), i);
  }
  const spec = draft.done(event);
  const place = (at: number) => restingPlace(draft.state, draft.changes.mapPos(at, 1), 1);
  /** What is put in around the words is not selected with them. */
  const edge = (at: number, other: number) => draft.changes.mapPos(at, at < other ? 1 : -1);
  return { ...spec, selection: anchor === head ? EditorSelection.single(place(head)) : EditorSelection.single(edge(anchor, head), edge(head, anchor)) };
}

/** Level 0 is an ordinary paragraph. */
export function setHeading(state: EditorState, level: number): TransactionSpec | null {
  return overAll(state, 'input.format', (draft, info) => {
    if (level === 0) return void (info.kind === 'heading' && plainer(draft, info));
    // A line with a checkbox cannot be a heading.
    if (info.task) return;
    if (info.kind === 'heading' && info.leaf?.name.startsWith('ATX')) return void draft.apply({ from: info.leaf.from, to: info.leaf.from + info.level, insert: '#'.repeat(level) });
    const flat = flatAt(draft.state, info);
    if (!flat) return;
    const setext = info.kind === 'heading' && info.leaf;
    const words = rewrite(flat, flat.text.replace(/(?:\\| *)\n/g, ' ').trimEnd());
    draft.apply([{ from: info.start, insert: `${'#'.repeat(level)} ` }, ...words, ...(setext ? [{ from: flatEnd(flat), to: draft.state.doc.lineAt(setext.to).to }] : [])]);
  });
}

/** Makes a list, changes one into another kind, or ends it. */
export function toggleList(state: EditorState, kind: ListKind): TransactionSpec | null {
  const all = chosen(state);
  const off = all.length > 0 && all.every((info) => listKind(info) === kind);
  return overAll(state, 'input.format', (draft, info, i) => {
    if (off) return void unlisted(draft, info);
    const mark = kind === 'number' ? `${i + 1}.` : '-';
    const box = kind === 'task' ? '[ ] ' : '';
    const own = info.items.findLast((item) => item.starts);
    if (own) {
      // A box can be in any list. Bullets and numbers are the whole list's.
      if (kind === 'task' ? !info.task : info.task) draft.apply({ from: bodyOf(info), to: info.start, insert: box });
      if (kind !== 'task' && own.ordered !== (kind === 'number')) remark(draft, own.mark.from, kind);
      return;
    }
    const flat = flatAt(draft.state, info);
    if (!flat) return;
    const lead = sameLead(draft.state, info);
    const from = info.kind === 'heading' && info.leaf?.name.startsWith('ATX') ? info.leaf.from : info.start;
    const changes: ChangeSpec[] = [{ from, to: info.start, insert: `${mark} ${box}` }];
    for (const part of flat.parts.slice(1)) changes.push({ from: part.from, insert: spaces(mark.length + 1) });
    if (info.kind === 'heading' && info.leaf) changes.push({ from: flatEnd(flat), to: draft.state.doc.lineAt(info.leaf.to).to });
    // Paragraphs that become items of one list need no blank lines between them.
    const next = all[i + 1];
    const lines = draft.state.facet(breaking);
    const last = lines ? info.line : draft.state.doc.lineAt(info.leaf?.to ?? info.line.to);
    if (next && !next.items.at(-1)?.starts) {
      let end = last;
      while (end.number < draft.state.doc.lines && draft.state.doc.line(end.number + 1).text.replace(/[\s>]/g, '') === '') end = draft.state.doc.line(end.number + 1);
      if (end.number > last.number) changes.push({ from: last.to, to: end.to });
    } else if (last.number < draft.state.doc.lines && draft.state.doc.line(last.number + 1).text.replace(/[\s>]/g, '') !== '') changes.push({ from: last.to, insert: `\n${gapOf(lead)}` });
    const above = info.line.number > 1 ? describe(draft.state, draft.state.doc.line(info.line.number - 1)) : null;
    if (!lines && above && above.kind === 'words' && above.items.length === 0) changes.push({ from: info.line.from, insert: `${gapOf(lead)}\n` });
    draft.apply(changes);
  });
}

/** Bullets for numbers or numbers for bullets, in the whole list. */
function remark(draft: Draft, at: number, kind: 'bullet' | 'number'): void {
  const { state } = draft;
  const item = describe(state, state.doc.lineAt(at)).items.find((one) => one.mark.from === at);
  const changes: ChangeSpec[] = [];
  marksOf(item?.node.parent ?? null).forEach((mark, i) => {
    const next = kind === 'number' ? `${i + 1}.` : '-';
    changes.push({ from: mark.from, to: mark.to, insert: next });
    const grow = next.length - (mark.to - mark.from);
    if (mark.parent && grow !== 0) changes.push(...shifted(state, mark.parent, grow, false));
  });
  const set = state.changes(changes);
  draft.apply(set);
  const { doc } = state;
  const last = item?.node.parent ? doc.lineAt(item.node.parent.to).number : 0;
  for (let number = item?.node.parent ? doc.lineAt(item.node.parent.from).number : 1; number <= last; number++) {
    if (describe(state, doc.line(number)).items.some((one) => one.starts)) standing(draft, draft.state.doc.lineAt(Math.min(draft.state.doc.length, set.mapPos(doc.line(number).to, 1))).from);
  }
}

/** A list or a footnote is quoted as a whole, since half of one would be two. */
export function toggleQuote(state: EditorState): TransactionSpec | null {
  if (state.readOnly) return null;
  const { main } = state.selection;
  const { doc } = state;
  const draft = new Draft(state);
  const a = top(state, infoAt(state, main.from));
  const z = infoAt(state, main.to);
  const lists = (info: LineInfo) => {
    let whole = info.leaf;
    for (let node = info.leaf ?? info.items.at(-1)?.node ?? null; node && node.name !== 'Blockquote'; node = node.parent) if (/List$|^Footnote$/.test(node.name)) whole = node;
    return whole;
  };
  const first = doc.lineAt(Math.min(a.line.from, lists(a)?.from ?? a.line.from)).number;
  const last = doc.lineAt(Math.max(z.line.to, lists(z)?.to ?? 0)).number;
  const inside = a.quotes > 0 && z.quotes > 0;
  const changes: ChangeSpec[] = [];
  const filled = (number: number) => number >= 1 && number <= doc.lines && doc.line(number).text.trim() !== '';
  if (filled(first - 1)) changes.push({ from: doc.line(first).from, insert: '\n' });
  for (let number = first; number <= last; number++) {
    const line = doc.line(number);
    if (!inside) {
      changes.push({ from: line.from, insert: line.text.trim() || main.empty ? '> ' : '>' });
      continue;
    }
    const mark = /^[ \t]*>[ \t]?/.exec(line.text);
    if (mark) changes.push({ from: line.from, to: line.from + mark[0].length });
  }
  if (filled(last + 1)) changes.push({ from: doc.line(last).to, insert: '\n' });
  const set = state.changes(changes);
  return { ...draft.apply(set).done('input.format'), selection: EditorSelection.single(set.mapPos(main.anchor, 1), set.mapPos(main.head, 1)) };
}

/** Words become code, and code becomes words. */
export function toggleCodeBlock(state: EditorState): TransactionSpec | null {
  if (state.readOnly) return null;
  const { main } = state.selection;
  const draft = new Draft(state);
  const here = infoAt(state, main.head);
  if (here.kind === 'code' && here.leaf) {
    const first = describe(state, state.doc.lineAt(here.leaf.from));
    const lead = sameLead(state, first);
    const lines: string[] = [];
    for (let number = firstLineOf(state, here); number <= state.doc.lineAt(here.leaf.to).number; number++) {
      const info = describe(state, state.doc.line(number));
      if (info.kind === 'code') lines.push(state.sliceDoc(info.start, info.line.to));
    }
    const words = lines.map((line) => guarded(literal(line.trim()))).filter(Boolean).join(`\n${gapOf(lead)}\n${lead}`);
    const end = state.doc.lineAt(here.leaf.to);
    const next = end.number < state.doc.lines && state.doc.line(end.number + 1).text.replace(/[\s>]/g, '') ? `\n${gapOf(lead)}` : '';
    return draft.apply({ from: bodyOf(first), to: end.to, insert: words + next }, bodyOf(first)).done('input.format');
  }
  const all = chosen(state);
  const [first] = all;
  const last = all.at(-1);
  if (!first || !last) return null;
  if (first.kind === 'blank') return insertBlock(state, '```\n\n```', 4);
  const defined = definedIn(state);
  const lead = sameLead(state, first);
  const lines = all.flatMap((info) => (shown(read(flatAt(state, info)?.text ?? '', defined).map((atom) => (atom.kind === 'soft' ? { ...atom, show: '\n' } : atom)))).split('\n'));
  const to = state.facet(breaking) ? last.line.to : state.doc.lineAt(last.leaf?.to ?? last.line.to).to;

  const fence = '`'.repeat(Math.max(3, ...lines.map((line) => (/^\s*(`{3,})/.exec(line)?.[1]?.length ?? 2) + 1)));
  const text = `${fence}\n${lines.map((line) => lead + line).join('\n')}\n${lead}${fence}`;
  const from = bodyOf(first);
  return draft.apply({ from, to, insert: text }, from + text.length - fence.length - 1 - lead.length).done('input.format');
}

/** Adds or removes bold and the like on what is selected, or for what is typed next. */
export function toggleLook(state: EditorState, look: 'strong' | 'em' | 'strike' | 'code'): TransactionSpec | null {
  if (state.readOnly) return null;
  const { main } = state.selection;
  const now = looksAt(state);
  if (main.empty) {
    const flat = flatAt(state, infoAt(state, main.head));
    if (!flat) return null;
    const wraps = state.field(pending) ?? wrapsAt(read(flat.text, definedIn(state)), toFlat(flat, main.head));
    const rest = wraps.filter((wrap) => wrap.format !== look);
    return { effects: setPending.of(now.has(look) ? rest : [...rest, wrapFor(look)]) };
  }
  return onWords(state, wrapFor(look), !now.has(look));
}

/** The same for a link. An empty address removes it. */
export function setLink(state: EditorState, address: string | null): TransactionSpec | null {
  if (state.readOnly) return null;
  const { main } = state.selection;
  if (!main.empty) return onWords(state, linkTo(address ?? ''), address !== null);
  const flat = flatAt(state, infoAt(state, main.head));
  if (!flat) return null;
  const wrap = wrapsAt(read(flat.text, definedIn(state)), toFlat(flat, main.head)).find((one) => one.format === 'link');
  if (!wrap) return null;
  const { text } = format(flat.text, wrap.from, wrap.to, linkTo(address ?? ''), address !== null, definedIn(state));
  return { changes: rewrite(flat, text), annotations: exact.of(true), userEvent: 'input.format' };
}

/** The link around the cursor: its words and where it goes. */
export function linkAt(state: EditorState, at = state.selection.main.head): { from: number; to: number; address: string } | null {
  const flat = flatAt(state, infoAt(state, at));
  if (!flat) return null;
  const wrap = wrapsAt(read(flat.text, definedIn(state)), toFlat(flat, at)).find((one) => one.format === 'link');
  if (!wrap) return null;
  const address = addressOf(wrap, flat.text.slice(wrap.from, wrap.to), namesIn(state));
  return { from: toFile(flat, wrap.from), to: toFile(flat, wrap.to), address };
}

/** Where the link at the cursor starts, if it is all there is in its paragraph.
 * With a "!" there, it is the thing itself. */
export function linkAlone(state: EditorState, at = state.selection.main.head): number | null {
  const info = infoAt(state, at);
  const flat = info.kind === 'words' ? flatAt(state, info) : null;
  if (!flat) return null;
  const wrap = wrapsAt(read(flat.text, definedIn(state)), toFlat(flat, at)).find((one) => one.format === 'link');
  if (!wrap?.open.startsWith('[')) return null;
  const from = wrap.from - wrap.open.length;
  return flat.text.trim() === flat.text.slice(from, wrap.to + wrap.close.length) ? toFile(flat, from) : null;
}

function onWords(state: EditorState, wrap: Wrap, on: boolean): TransactionSpec | null {
  const { main } = state.selection;
  const draft = new Draft(state);
  const defined: Defined = definedIn(state);
  const all = chosen(state);
  let from = main.from;
  let to = main.to;
  for (const info of all.toReversed()) {
    const flat = flatAt(state, info);
    if (!flat) continue;
    const a = main.from <= flatStart(flat) ? 0 : toFlat(flat, main.from);
    const z = main.to >= flatEnd(flat) ? flat.text.length : toFlat(flat, main.to);
    if (z <= a) continue;
    const done = format(flat.text, a, z, wrap, on, defined);
    const changes = rewrite(flat, done.text);
    const set = draft.state.changes(changes);
    const last = info === all.at(-1);
    if (last) to = landed(flat, changes, set, done.to);
    else to = set.mapPos(to, 1);
    from = info === all[0] ? landed(flat, changes, set, done.from) : set.mapPos(from, -1);
    draft.apply(set);
  }
  if (draft.changes.empty) return null;
  const spec = draft.done('input.format');
  return { ...spec, selection: main.anchor <= main.head ? EditorSelection.single(from, to) : EditorSelection.single(to, from) };
}

/** Puts a block of its own here: in place of an empty paragraph, or after this one. */
export function insertBlock(state: EditorState, text: string, cursor = text.length): TransactionSpec {
  const draft = new Draft(state).clear();
  const here = draft.state.doc.lineAt(draft.head);
  if (isOpenBreak(draft.state, here)) draft.apply(openBreak(draft.state, here));
  const spare = excess(draft.state, infoAt(draft.state, draft.head));
  if (spare) draft.apply({ ...spare });
  const { state: now } = draft;
  const info = infoAt(now, draft.head);
  const first = top(now, info);
  const lead = sameLead(now, first);
  const lines = (words: string) => words.split('\n').join(`\n${lead}`);
  const at = lines(text.slice(0, cursor)).length;
  if (first.kind === 'blank' || (first.kind === 'words' && flatAt(now, first)?.text.trim() === '')) {
    const { doc } = now;
    const blank = (number: number) => number > doc.lines || doc.line(number).text.replace(/[\s>]/g, '') === '';
    const after = blank(first.line.number + 1) ? '' : `\n${gapOf(lead)}`;
    return draft.apply({ from: first.start, to: first.line.to, insert: lines(text) + after }, first.start + at).done('input');
  }
  const last = now.doc.lineAt(info.leaf?.to ?? info.line.to);
  const gap = `\n${gapOf(lead)}\n${lead}`;
  const next = last.number < now.doc.lines ? now.doc.line(last.number + 1) : null;
  const after = next && next.text.replace(/[\s>]/g, '') !== '' ? `\n${gapOf(lead)}` : '';
  return draft.apply({ from: last.to, insert: gap + lines(text) + after }, last.to + gap.length + at).done('input');
}

/** A line across the page. "- ---" would be one as a whole, so in a list it is made of stars. */
export function insertRule(state: EditorState): TransactionSpec {
  const item = infoAt(state, state.selection.main.from).items.at(-1);
  return insertBlock(state, item && state.sliceDoc(item.mark.from, item.mark.to) === '-' ? '***' : '---');
}

/** A new paragraph after whatever the cursor is in. */
export function paragraphBelow(state: EditorState, at = state.selection.main.head): TransactionSpec {
  const draft = new Draft(state);
  return below(draft, infoAt(state, at), '').done('input');
}

/** The place right under or over a table or the like. Makes a paragraph there if
 * there is none. */
export function besideBlock(state: EditorState, at: number, under: boolean): TransactionSpec {
  const { doc } = state;
  for (let number = doc.lineAt(at).number + (under ? 1 : -1); number >= 1 && number <= doc.lines; number += under ? 1 : -1) {
    const info = describe(state, doc.line(number));
    if (info.kind === 'blank' && !isEmptyParagraph(state, info)) continue;
    if (isOpen(state, info)) return { selection: { anchor: under ? info.start : info.line.to }, userEvent: 'select', scrollIntoView: true };
    break;
  }
  if (under) return paragraphBelow(state, at);
  const { from } = doc.lineAt(at);
  return { changes: { from, insert: '\n\n' }, selection: { anchor: from }, annotations: exact.of(true), userEvent: 'input', scrollIntoView: true };
}

/** Pastes Markdown: its first and last paragraphs join the words around it. */
export function insertMarkdown(state: EditorState, text: string, event = 'input.paste'): TransactionSpec {
  const clean = text.replace(/\r\n?/g, '\n').replace(/^\n+|\n\s*$/g, '');
  const draft = new Draft(state).clear();
  const { state: now, head } = draft;
  const info = infoAt(now, head);
  const flat = flatAt(now, info);
  if (!flat || info.kind === 'code' || info.kind === 'raw') {
    const lead = info.kind === 'code' ? sameLead(now, info) : '';
    const insert = text.replace(/\r\n?/g, '\n').split('\n').join(`\n${lead}`);
    return draft.apply({ from: head, insert }, head + insert.length).done(event);
  }
  const at = toFlat(flat, head);
  const defined = definedIn(now);
  const [left, right] = split(flat.text, at, defined);
  const blocks = clean.split('\n');
  const start = now.update({ changes: { from: 0, to: now.doc.length, insert: clean }, annotations: exact.of(true) }).state;
  const one = describe(start, start.doc.line(1));
  const plain = (line: LineInfo) => line.kind === 'words' && line.items.length === 0 && line.quotes === 0 && !line.footnote;
  const single = plain(one) && flatAt(start, one)?.parts.length === blocks.length;
  const lead = sameLead(now, top(now, info));
  const within = (words: string) => words.split('\n').map((line, i) => (i === 0 ? line : line.trim() ? lead + line : gapOf(lead))).join('\n');
  if (single) {
    const middle = join(left, clean, defined);
    const whole = join(middle.text, right, defined);
    const changes = rewrite(flat, whole.text).map((piece) => ({ ...piece, insert: within(piece.insert) }));
    const set = now.changes(changes);
    const end = whole.at + (whole.text.slice(0, whole.at).match(/\n/g)?.length ?? 0) * lead.length - (flat.text.slice(0, at).match(/\n/g)?.length ?? 0) * lead.length;
    return draft.apply(set, Math.min(set.newLength, flatStart(flat) + end + (flat.parts.filter((part) => part.at <= at).reduce((sum, part, i, list) => sum + (i > 0 ? part.from - (list[i - 1]?.to ?? 0) - 1 : 0), 0)))).done(event);
  }
  const empty = left.trim() === '';
  const gap = `\n${gapOf(lead)}\n${lead}`;
  const own = top(now, info);
  const from = empty ? (own.items.some((item) => item.starts) || own.kind === 'heading' ? flatStart(flat) : own.start) : flatStart(flat);
  const before = empty ? '' : `${left.trimEnd()}${gap}`;
  const words = right.trim() ? `${gap}${guarded(right.trimStart())}` : '';
  const insert = `${before}${within(clean)}${words}`;
  const last = now.doc.lineAt(own.leaf?.to ?? own.line.to);
  const next = last.number < now.doc.lines ? now.doc.line(last.number + 1) : null;
  const after = next && next.text.replace(/[\s>]/g, '') !== '' ? `\n${gapOf(lead)}` : '';
  draft.apply({ from, to: Math.max(from, own.kind === 'heading' ? last.to : flatEnd(flat)), insert: insert + after }, from + insert.length - words.length);
  const rest = restingPlace(draft.state, draft.head, -1);
  return { ...draft.done(event), selection: EditorSelection.single(rest) };
}

/** "| a | b |" typed by hand, then Enter. */
function tableFrom(text: string): string | null {
  if (!/^\|.+\|\s*$/.test(text) || text.includes('\n')) return null;
  const cells = text.trim().slice(1, -1).split(/(?<!\\)\|/).map((cell) => cell.trim());
  if (cells.length < 2) return null;
  return `| ${cells.join(' | ')} |\n| ${cells.map((cell) => '-'.repeat(Math.max(3, cell.length))).join(' | ')} |\n| ${cells.map((cell) => spaces(Math.max(3, cell.length))).join(' | ')} |`;
}


