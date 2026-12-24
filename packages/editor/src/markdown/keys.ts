// Keys on a page. Arrows step over what is hidden, and Backspace takes what is
// seen.

import { redo, undo } from '@codemirror/commands';
import { syntaxTree } from '@codemirror/language';
import { EditorSelection, type EditorState, type Extension, Prec, type SelectionRange } from '@codemirror/state';
import { EditorView, type KeyBinding, keymap } from '@codemirror/view';
import { backspace, deleteForward, nearby } from './blocks.ts';
import { closed, type Command, COMMANDS } from './commands.ts';
import { infoAt, isOpen, toFlat, flatAt } from './lines.ts';
import { atomsOf } from './reading.ts';
import { focusTable } from './table.ts';

/** Runs a command on a page. False when it has nothing to do there. */
export const run = (command: Command) => (view: EditorView): boolean => {
  const spec = command(view.state);
  if (!spec) return false;
  view.dispatch(spec);
  return true;
};

const remove = (forward: boolean, how: 'letter' | 'word' | 'line') => (view: EditorView): boolean => {
  const { state } = view;
  if (state.readOnly) return true;
  if (state.selection.ranges.some((range) => !range.empty)) {
    view.dispatch({ ...state.replaceSelection(''), userEvent: 'delete.selection', scrollIntoView: true });
    return true;
  }
  if (state.selection.ranges.length > 1) return false;
  const { main } = state.selection;
  const spec = forward ? deleteForward(state) : backspace(state);
  if (spec) {
    view.dispatch(spec);
    return true;
  }
  let to = nearby(state, main.head, forward, how === 'word');
  if (how === 'line') {
    const edge = view.moveToLineBoundary(main, forward).head;
    if (edge !== main.head) to = edge;
  }
  if (to === null || to === main.head) return true;
  const event = forward ? 'delete.forward' : 'delete.backward';
  view.dispatch({ changes: { from: Math.min(to, main.head), to: Math.max(to, main.head) }, userEvent: event, scrollIntoView: true });
  return true;
};

/** How many things come before a place in its paragraph. */
function countTo(view: EditorView, at: number): string {
  const info = infoAt(view.state, at);
  const flat = flatAt(view.state, info);
  if (!flat) return String(at);
  const here = toFlat(flat, at);
  const atoms = atomsOf(view.state, flat);
  const before = atoms.filter((atom) => atom.at + atom.src.length <= here).length;
  // The edge of code can be seen, so both sides of it are a place.
  const edge = atoms.some((atom) => atom.wraps.some((wrap) => wrap.format === 'code' && (here < wrap.from ? here === wrap.from - wrap.open.length : here > wrap.to && here === wrap.to + wrap.close.length)));
  return `${flat.parts[0]?.from}:${before}${edge ? 'e' : ''}`;
}

const move = (view: EditorView, extend: boolean, how: (range: SelectionRange) => SelectionRange): boolean => {
  const ranges = view.state.selection.ranges.map((range) => {
    const to = how(range);
    return extend ? EditorSelection.range(range.anchor, to.head, to.goalColumn) : to;
  });
  const next = EditorSelection.create(ranges, view.state.selection.mainIndex);
  if (next.eq(view.state.selection, true)) return false;
  view.dispatch({ selection: next, scrollIntoView: true, userEvent: 'select' });
  return true;
};

const aside = (forward: boolean, extend: boolean) => (view: EditorView): boolean =>
  move(view, extend, (range) => {
    if (!range.empty && !extend) return EditorSelection.cursor(forward ? range.to : range.from);
    const start = countTo(view, range.head);
    let next = range;
    for (let i = 0; i < 6; i++) {
      const to = view.moveByChar(next, forward);
      if (to.head === next.head) break;
      next = to;
      if (countTo(view, to.head) !== start && isOpen(view.state, infoAt(view.state, to.head))) break;
    }
    return next;
  });

/** The first table on the way from one place to another. */
function tableBetween(state: EditorState, from: number, to: number): number | null {
  const found: number[] = [];
  syntaxTree(state).iterate({
    from: Math.min(from, to),
    to: Math.max(from, to),
    enter(node) {
      if (node.name === 'Table') found.push(node.from);
      return /^(Document|Blockquote|BulletList|OrderedList|ListItem|Footnote)$/.test(node.name);
    },
  });
  return (from < to ? found[0] : found.at(-1)) ?? null;
}

const upDown = (forward: boolean, extend: boolean) => (view: EditorView): boolean => {
  const { state } = view;
  const { main } = state.selection;
  let found: SelectionRange | null = null;
  let next = main;
  for (let i = 0; i < 200; i++) {
    const to = view.moveVertically(next, forward);
    if (to.head === next.head) break;
    const info = infoAt(state, to.head);
    const table = extend ? null : tableBetween(state, next.head, to.head);
    if (table !== null && focusTable(view, table, forward ? 'first' : 'last')) return true;
    next = to;
    if (isOpen(state, info)) {
      found = to;
      break;
    }
  }
  if (found) return move(view, extend, () => found);
  if (extend) return move(view, true, () => EditorSelection.cursor(forward ? state.doc.length : 0));
  // Below the last block there is always room for another paragraph.
  const info = infoAt(state, main.head);
  const table = tableBetween(state, main.head, forward ? state.doc.length : 0);
  if (table !== null && focusTable(view, table, forward ? 'first' : 'last')) return true;
  if (forward && !state.readOnly && info.kind !== 'words' && info.kind !== 'heading' && info.kind !== 'blank') return run(closed(COMMANDS.below))(view);
  return move(view, false, () => EditorSelection.cursor(forward ? state.doc.lineAt(main.head).to : state.doc.lineAt(main.head).from));
};

const both = (key: string, forward: boolean, how: (forward: boolean, extend: boolean) => (view: EditorView) => boolean): KeyBinding => ({ key, run: how(forward, false), shift: how(forward, true), preventDefault: true });

const keys: KeyBinding[] = [
  { key: 'Enter', run: run(COMMANDS.enter), shift: run(COMMANDS.softBreak) },
  { key: 'Mod-Enter', run: run(COMMANDS.below) },
  { key: 'Backspace', run: remove(false, 'letter'), shift: remove(false, 'letter') },
  { key: 'Delete', run: remove(true, 'letter') },
  { key: 'Mod-Backspace', mac: 'Alt-Backspace', run: remove(false, 'word') },
  { key: 'Mod-Delete', mac: 'Alt-Delete', run: remove(true, 'word') },
  { mac: 'Mod-Backspace', run: remove(false, 'line') },
  { mac: 'Mod-Delete', run: remove(true, 'line') },
  { mac: 'Ctrl-h', run: remove(false, 'letter') },
  { mac: 'Ctrl-d', run: remove(true, 'letter') },
  both('ArrowLeft', false, aside),
  both('ArrowRight', true, aside),
  both('ArrowUp', false, upDown),
  both('ArrowDown', true, upDown),
  { key: 'Tab', run: run(COMMANDS.deeper), shift: run(COMMANDS.shallower) },
  { key: 'Mod-b', run: run(COMMANDS.bold), preventDefault: true },
  { key: 'Mod-i', run: run(COMMANDS.italic), preventDefault: true },
  { key: 'Mod-Shift-x', run: run(COMMANDS.strike), preventDefault: true },
  { key: 'Mod-e', run: run(COMMANDS.code), preventDefault: true },
  { key: 'Mod-Alt-0', run: run(COMMANDS.text), preventDefault: true },
  { key: 'Mod-Alt-1', run: run(COMMANDS.title), preventDefault: true },
  { key: 'Mod-Alt-2', run: run(COMMANDS.heading), preventDefault: true },
  { key: 'Mod-Alt-3', run: run(COMMANDS.subheading), preventDefault: true },
  { key: 'Mod-Shift-7', run: run(COMMANDS.numbers), preventDefault: true },
  { key: 'Mod-Shift-8', run: run(COMMANDS.bullets), preventDefault: true },
  { key: 'Mod-Shift-9', run: run(COMMANDS.tasks), preventDefault: true },
  { key: 'Mod-Shift-.', run: run(COMMANDS.quote), preventDefault: true },
  { key: 'Mod-Alt-c', run: run(COMMANDS.codeBlock), preventDefault: true },
  { key: 'Mod-z', run: undo, preventDefault: true },
  { key: 'Mod-y', mac: 'Mod-Shift-z', run: redo, preventDefault: true },
];

/** A click below the page goes on writing there. */
const below = EditorView.domEventHandlers({
  mousedown(event, view) {
    const { doc } = view.state;
    const last = view.lineBlockAt(doc.length);
    if (event.button !== 0 || view.state.readOnly || event.clientY < view.documentTop + last.bottom + 4 || event.detail > 1) return false;
    const info = infoAt(view.state, doc.length);
    if (isOpen(view.state, info) || info.kind === 'blank') return false;
    event.preventDefault();
    view.dispatch(COMMANDS.below(view.state.update({ selection: { anchor: doc.length } }).state) ?? {});
    view.focus();
    return true;
  },
});

export const pageKeys: Extension = [Prec.high(keymap.of(keys)), below];
