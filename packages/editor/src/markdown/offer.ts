// What the page offers while somebody types: "/" for things to put in, and "[["
// or "@" for things to link to.

import { autocompletion, closeCompletion, type Completion, CompletionContext, type CompletionResult, completionStatus, selectedCompletion, startCompletion } from '@codemirror/autocomplete';
import { type EditorState, type Extension, Prec, type TransactionSpec } from '@codemirror/state';
import { type EditorView, keymap } from '@codemirror/view';
import { addFiles } from './clip.ts';
import { insertBlock } from './blocks.ts';
import { type Command, type CommandName, COMMANDS } from './commands.ts';
import { type Found, hosts } from './hosts.ts';
import { linkTo, literal } from './inline.ts';
import { describe } from './lines.ts';
import { exact } from './settle.ts';
import { focusTable } from './table.ts';

interface Thing {
  name: CommandName | 'picture' | 'link' | 'embed';
  label: string;
  /** Other words somebody may type for it. */
  also: string;
  keys?: string;
}

const mac = typeof navigator !== 'undefined' && /Mac|iP(?:hone|ad)/.test(navigator.platform);
const keys = (text: string) => (mac ? text : text.replace(/\u2318/g, 'Ctrl ').replace(/\u2325/g, 'Alt ').replace(/\u21e7/g, 'Shift '));

export const THINGS: Thing[] = [
  { name: 'text', label: 'Text', also: 'paragraph plain normal', keys: '\u2318\u23250' },
  { name: 'title', label: 'Title', also: 'heading 1 h1 big', keys: '\u2318\u23251' },
  { name: 'heading', label: 'Heading', also: 'heading 2 h2 section', keys: '\u2318\u23252' },
  { name: 'subheading', label: 'Small heading', also: 'heading 3 h3 subheading', keys: '\u2318\u23253' },
  { name: 'bullets', label: 'List', also: 'bullets bulleted points unordered', keys: '\u2318\u21e78' },
  { name: 'numbers', label: 'Numbered list', also: 'ordered steps 1', keys: '\u2318\u21e77' },
  { name: 'tasks', label: 'Checklist', also: 'tasks todo checkbox', keys: '\u2318\u21e79' },
  { name: 'table', label: 'Table', also: 'grid rows columns' },
  { name: 'picture', label: 'Picture', also: 'image photo file upload' },
  { name: 'link', label: 'Link to something', also: 'file folder node page embed mention' },
  { name: 'embed', label: 'Show something here', also: 'embed node table page view card calendar' },
  { name: 'quote', label: 'Quote', also: 'blockquote', keys: '\u2318\u21e7.' },
  { name: 'codeBlock', label: 'Code', also: 'block source program', keys: '\u2318\u2325C' },
  { name: 'rule', label: 'Line', also: 'divider rule separator horizontal' },
];

/** Changes something first and then runs a command, as one step. */
export function then(state: EditorState, changes: { from: number; to: number; insert?: string }, command: Command): TransactionSpec {
  const first = state.update({ changes, annotations: exact.of(true) });
  const spec = command(first.state);
  if (!spec) return { changes, annotations: exact.of(true), userEvent: 'input' };
  const next = first.state.update(spec);
  return { changes: first.changes.compose(next.changes), selection: next.newSelection, effects: next.effects, annotations: exact.of(true), userEvent: 'input', scrollIntoView: true };
}

const fits = (thing: { label: string; also: string }, query: string) => {
  const words = `${thing.label} ${thing.also}`.toLowerCase().split(' ');
  return query.toLowerCase().split(' ').filter(Boolean).every((part) => words.some((word) => word.startsWith(part)));
};

const inWords = ({ state, pos }: CompletionContext) => {
  const { kind } = describe(state, state.doc.lineAt(pos));
  return kind === 'words' || kind === 'blank' || kind === 'heading';
};

function things(context: CompletionContext): CompletionResult | null {
  const found = context.matchBefore(/(?:^|[\s\]])\/[\p{L}\d ]{0,24}$/u);
  if (!found || !inWords(context)) return null;
  const from = found.from + found.text.indexOf('/');
  const query = found.text.slice(found.text.indexOf('/') + 1);
  if (query.startsWith(' ')) return null;
  const all = context.state.facet(hosts);
  const options = THINGS.filter((thing) => (thing.name !== 'picture' || all.add) && (thing.name !== 'link' || all.find) && (thing.name !== 'embed' || (all.find && all.card)) && fits(thing, query)).map((thing): Completion => ({
    label: thing.label,
    ...(thing.keys ? { detail: keys(thing.keys) } : {}),
    apply: (view, _completion, start, end) => put(view, thing.name, start, end),
  }));
  return options.length > 0 ? { from, options, filter: false } : null;
}

function put(view: EditorView, name: Thing['name'], from: number, to: number): void {
  const { state } = view;
  if (name === 'link' || name === 'embed') {
    const insert = name === 'link' ? '[[' : '![[';
    return view.dispatch({ changes: { from, to, insert }, selection: { anchor: from + insert.length }, userEvent: 'input.type', annotations: exact.of(true) });
  }
  if (name === 'picture') {
    view.dispatch({ changes: { from, to }, annotations: exact.of(true), userEvent: 'input' });
    return pickPicture(view);
  }
  view.dispatch(then(state, { from, to }, COMMANDS[name]));
  if (name === 'table') enterTable(view);
}

/** Into the first cell of a table that was just made. */
export function enterTable(view: EditorView): void {
  focusTable(view, view.state.selection.main.head, 'first');
}

/** Asks for a picture from this device. */
export function pickPicture(view: EditorView): void {
  const pick = document.createElement('input');
  pick.type = 'file';
  pick.accept = 'image/*';
  pick.multiple = true;
  pick.addEventListener('change', () => addFiles(view, [...(pick.files ?? [])]));
  pick.click();
}

/** What somebody is looking for, after "[[" or "@". After "![[" it is shown here,
 * and not only linked to. */
function asking(context: CompletionContext): { from: number; query: string; want: 'anything' | 'people'; embed: boolean } | null {
  if (!inWords(context)) return null;
  const named = context.matchBefore(/\[\[[^\]\n]{0,60}$/);
  const found = named ?? context.matchBefore(/(?:^|[\s(])@[\p{L}\d.-]{0,40}$/u);
  if (!found) return null;
  const start = named ? found.from + found.text.lastIndexOf('[[') : found.from + found.text.indexOf('@');
  const embed = named !== null && context.state.facet(hosts).card !== undefined && context.state.sliceDoc(Math.max(0, start - 1), start) === '!';
  return { from: embed ? start - 1 : start, query: context.state.sliceDoc(start + (named ? 2 : 1), context.pos), want: named ? 'anything' : 'people', embed };
}

async function links(context: CompletionContext): Promise<CompletionResult | null> {
  const { find, suggest } = context.state.facet(hosts);
  const asked = asking(context);
  if (!find || !asked || (asked.want === 'people' && suggest?.['@'])) return null;
  const { from, query, want, embed } = asked;
  const all = (await find(query, want)).filter((one) => !embed || !one.person);
  if (context.aborted) return null;
  // Somebody typed on meanwhile. CodeMirror asks again after an answer that does
  // not fit any more, and after none it waits for the next key.
  if (all.length === 0) return context.view && context.view.state.doc !== context.state.doc ? { from, options: [], filter: false } : null;
  const options = all.slice(0, 12).map((one): Completion => ({
    label: one.name,
    ...(one.about ? { detail: one.about } : {}),
    apply: (view, _completion, start, end) => choose(view, one, start, end, embed),
  }));
  return { from, options, filter: false };
}

/** Puts in the link, right away or once what it leads to is there. */
function choose(view: EditorView, one: Found, from: number, to: number, embed: boolean): void {
  if (!one.make) return view.dispatch(embed ? shownHere(view.state, one, from, to) : linked(view.state, one, from, to));
  const typed = view.state.sliceDoc(from, to);
  closeCompletion(view);
  void one.make().then((made) => made && later(view, made, from, to, typed, embed));
}

/** Puts in a link that took a moment. Whatever was typed meanwhile stays where it
 * is, after the link. */
function later(view: EditorView, one: Found, from: number, to: number, typed: string, embed: boolean): void {
  const now = view.state;
  if (now.sliceDoc(from, to) !== typed) return;
  if (embed) return view.dispatch(shownHere(now, one, from, to));
  const spec = linked(now, one, from, to);
  if (now.selection.main.head === to) return view.dispatch(spec);
  const changes = now.changes(spec.changes ?? []);
  view.dispatch({ ...spec, selection: now.selection.map(changes, 1) });
  // Until now that was part of an unfinished link. It may ask for something too.
  startCompletion(view);
}

/** A link in place of some letters, with one space after it. */
export function linked(state: EditorState, { address, name, person }: Found, from: number, to: number): TransactionSpec {
  const { open, close } = linkTo(address);
  // One space after it, and the cursor behind that. A line that ends here is no
  // space: going past it would be the next line.
  const spaced = /^[ \t]/.test(state.sliceDoc(to, to + 1));
  const insert = `${open}${person ? '@' : ''}${literal(name)}${close}${spaced ? '' : ' '}`;
  return { changes: { from, to, insert }, selection: { anchor: from + insert.length + (spaced ? 1 : 0) }, annotations: exact.of(true), userEvent: 'input.complete', scrollIntoView: true };
}

/** The thing itself in place of some letters, in a paragraph of its own. */
export function shownHere(state: EditorState, { address, name }: Pick<Found, 'address' | 'name'>, from: number, to: number): TransactionSpec {
  const { open, close } = linkTo(address);
  // The space before it was for a word that is not coming.
  const before = state.sliceDoc(describe(state, state.doc.lineAt(from)).start, from);
  return { ...then(state, { from: from - (before.length - before.trimEnd().length), to }, (now) => insertBlock(now, `!${open}${literal(name)}${close}`)), userEvent: 'input.complete' };
}

/** Somebody who types fast presses Enter before the menu has caught up. */
function early(view: EditorView): boolean {
  const { state } = view;
  if (completionStatus(state) === null || (completionStatus(state) === 'active' && selectedCompletion(state))) return false;
  const context = new CompletionContext(state, state.selection.main.head, false, view);
  const take = (found: CompletionResult | null) => {
    const [first] = found?.options ?? [];
    if (!found || !first || typeof first.apply !== 'function' || view.state.doc !== state.doc) return false;
    closeCompletion(view);
    first.apply(view, first, found.from, state.selection.main.head);
    return true;
  };
  const now = state.facet(hosts).suggest ? signs(context) : things(context);
  if (now) return take(now);
  const asked = asking(context);
  const { find } = state.facet(hosts);
  if (!asked || !find) return false;
  const { from, query, want, embed } = asked;
  const to = state.selection.main.head;
  const typed = state.sliceDoc(from, to);
  void find(query, want).then(async (all) => {
    const first = all.find((one) => !embed || !one.person);
    const now = view.state;
    if (now.sliceDoc(from, to) !== typed) return;
    if (!first) return void (now.doc === state.doc && view.dispatch(COMMANDS.enter(now) ?? {}));
    closeCompletion(view);
    const made = first.make ? await first.make() : first;
    if (made) later(view, made, from, to, typed, embed);
  });
  return true;
}

/** Right after a letter it looks for what it could offer, and there is no menu to shut
 * yet. So Escape goes on to whatever is around the page, such as a quick look. */
function nothingToShut(view: EditorView): boolean {
  if (completionStatus(view.state) === 'pending') closeCompletion(view);
  return false;
}

/** What the bar around a small editor offers after a sign of its own. */
function signs(context: CompletionContext): CompletionResult | null {
  const { suggest } = context.state.facet(hosts);
  const found = suggest ? context.matchBefore(/(?:^|[\s(])([@/:#])[\p{L}\d._+-]{0,40}$/u) : null;
  if (!suggest || !found || !inWords(context)) return null;
  const from = found.from + (/^[\s(]/.test(found.text) ? 1 : 0);
  const sign = context.state.sliceDoc(from, from + 1);
  const typed = context.state.sliceDoc(from + 1, context.pos);
  // A command only counts at the very beginning, and one letter after a colon is a smile.
  if ((sign === '/' && from > 0) || (sign === ':' && typed.length < 2)) return null;
  const options = suggest[sign]?.(typed).slice(0, 8).map((one): Completion => ({
    label: one.name,
    ...(one.note ? { detail: one.note } : {}),
    apply: (view, _completion, start, end) => {
      if (one.address) return view.dispatch(linked(view.state, { address: one.address, name: one.text ?? one.name, person: sign === '@' }, start, end));
      const insert = `${sign === ':' ? '' : sign}${one.text ?? one.name} `;
      view.dispatch({ changes: { from: start, to: end, insert }, selection: { anchor: start + insert.length }, annotations: exact.of(true), userEvent: 'input.complete', scrollIntoView: true });
    },
  })) ?? [];
  return options.length > 0 ? { from, options, filter: false } : null;
}

const menu = (sources: ((context: CompletionContext) => CompletionResult | null | Promise<CompletionResult | null>)[], tooltipClass: string): Extension => autocompletion({
  override: sources,
  icons: false,
  activateOnTypingDelay: 0,
  interactionDelay: 0,
  maxRenderedOptions: 20,
  tooltipClass: () => tooltipClass,
});

const quick = Prec.highest(keymap.of([{ key: 'Enter', run: early }, { key: 'Escape', run: nothingToShut }]));
export const offers: Extension = [quick, menu([things, links], 'ed-offers')];
/** Without the menu of things to put in, which is for pages. */
export const smallOffers: Extension = [quick, menu([signs, links], 'ed-offers')];
