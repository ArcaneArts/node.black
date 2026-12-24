// What the page offers while somebody types: "/" for things to put in, and "[["
// or "@" for things to link to.

import { autocompletion, type Completion, type CompletionContext, type CompletionResult } from '@codemirror/autocomplete';
import { type EditorState, type Extension, type TransactionSpec } from '@codemirror/state';
import type { EditorView } from '@codemirror/view';
import { addFiles } from './clip.ts';
import { type Command, type CommandName, COMMANDS } from './commands.ts';
import { type Found, hosts } from './hosts.ts';
import { linkTo, literal } from './inline.ts';
import { describe } from './lines.ts';
import { exact } from './settle.ts';
import { focusTable } from './table.ts';

interface Thing {
  name: CommandName | 'picture' | 'link';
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
  const options = THINGS.filter((thing) => (thing.name !== 'picture' || all.add) && (thing.name !== 'link' || all.find) && fits(thing, query)).map((thing): Completion => ({
    label: thing.label,
    ...(thing.keys ? { detail: keys(thing.keys) } : {}),
    apply: (view, _completion, start, end) => put(view, thing.name, start, end),
  }));
  return options.length > 0 ? { from, options, filter: false } : null;
}

function put(view: EditorView, name: Thing['name'], from: number, to: number): void {
  const { state } = view;
  if (name === 'link') return view.dispatch({ changes: { from, to, insert: '[[' }, selection: { anchor: from + 2 }, userEvent: 'input.type', annotations: exact.of(true) });
  if (name === 'picture') {
    view.dispatch({ changes: { from, to }, annotations: exact.of(true), userEvent: 'input' });
    return pickPicture(view);
  }
  view.dispatch(then(state, { from, to }, COMMANDS[name]));
  if (name === 'table') enterTable(view);
}

/** Into the first cell of a table that was just made. */
export function enterTable(view: EditorView): void {
  const { head } = view.state.selection.main;
  requestAnimationFrame(() => focusTable(view, head, 'first'));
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

async function links(context: CompletionContext): Promise<CompletionResult | null> {
  const { find } = context.state.facet(hosts);
  if (!find || !inWords(context)) return null;
  const named = context.matchBefore(/\[\[[^\]\n]{0,60}$/);
  const person = named ? null : context.matchBefore(/(?:^|[\s(])@[\p{L}\d.-]{0,40}$/u);
  const found = named ?? person;
  if (!found) return null;
  const from = named ? found.from + found.text.lastIndexOf('[[') : found.from + found.text.indexOf('@');
  const query = context.state.sliceDoc(from + (named ? 2 : 1), context.pos);
  const all = await find(query, named ? 'anything' : 'people');
  if (context.aborted || all.length === 0) return null;
  const options = all.slice(0, 12).map((one): Completion => ({
    label: one.name,
    ...(one.about ? { detail: one.about } : {}),
    apply: (view, _completion, start, end) => view.dispatch(linked(view.state, one, start, end)),
  }));
  return { from, options, filter: false };
}

function linked(state: EditorState, { address, name, person }: Found, from: number, to: number): TransactionSpec {
  const { open, close } = linkTo(address);
  const after = state.sliceDoc(to, to + 1);
  const insert = `${open}${person ? '@' : ''}${literal(name)}${close}${/^\s/.test(after) ? '' : ' '}`;
  return { changes: { from, to, insert }, selection: { anchor: from + insert.length + (/^\s/.test(after) ? 1 : 0) }, annotations: exact.of(true), userEvent: 'input.complete', scrollIntoView: true };
}

export const offers: Extension = autocompletion({
  override: [things, links],
  icons: false,
  activateOnTypingDelay: 0,
  interactionDelay: 0,
  maxRenderedOptions: 20,
  tooltipClass: () => 'nb-offers',
});
