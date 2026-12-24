// Everything a key, a menu or a toolbar can do to a page, by name.

import type { EditorState, TransactionSpec } from '@codemirror/state';
import { enter, indent, insertBlock, insertMarkdown, insertRule, type ListKind, paragraphBelow, setHeading, setLink, softBreak, toggleCodeBlock, toggleList, toggleLook, toggleQuote } from './blocks.ts';
import { isOpenBreak } from './lines.ts';
import { exact, openBreak } from './settle.ts';

export type Command = (state: EditorState) => TransactionSpec | null;

/** A line break that got no words goes before anything else happens. */
export const closed = (command: Command): Command => (state) => {
  const line = state.doc.lineAt(state.selection.main.head);
  if (!isOpenBreak(state, line)) return command(state);
  const first = state.update({ changes: openBreak(state, line), annotations: exact.of(true) });
  const spec = command(first.state);
  if (!spec) return null;
  const next = first.state.update(spec);
  return { changes: first.changes.compose(next.changes), selection: next.newSelection, effects: next.effects, annotations: exact.of(true), userEvent: 'input', scrollIntoView: true };
};

export const COMMANDS = {
  enter,
  softBreak,
  bold: closed((state) => toggleLook(state, 'strong')),
  italic: closed((state) => toggleLook(state, 'em')),
  strike: closed((state) => toggleLook(state, 'strike')),
  code: closed((state) => toggleLook(state, 'code')),
  text: closed((state) => setHeading(state, 0)),
  title: closed((state) => setHeading(state, 1)),
  heading: closed((state) => setHeading(state, 2)),
  subheading: closed((state) => setHeading(state, 3)),
  bullets: closed((state) => toggleList(state, 'bullet')),
  numbers: closed((state) => toggleList(state, 'number')),
  tasks: closed((state) => toggleList(state, 'task')),
  quote: closed(toggleQuote),
  codeBlock: closed(toggleCodeBlock),
  rule: closed(insertRule),
  table: closed((state) => insertBlock(state, '|     |     |     |\n| --- | --- | --- |\n|     |     |     |\n|     |     |     |', 0)),
  deeper: closed((state) => indent(state, 1)),
  shallower: closed((state) => indent(state, -1)),
  below: closed(paragraphBelow),
  unlink: closed((state) => setLink(state, null)),
} satisfies Record<string, Command>;

export type CommandName = keyof typeof COMMANDS;
export const link = (address: string): Command => closed((state) => setLink(state, address));
export const markdown = (text: string): Command => closed((state) => insertMarkdown(state, text));
export type { ListKind };
