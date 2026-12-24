// Reading a paragraph takes a moment, and most of them did not change since the
// last key. So what was read is kept for a while.

import { type EditorState, type Extension, StateField, type Transaction } from '@codemirror/state';
import { type Atom, type Defined, read } from './inline.ts';
import { definitions, type Flat } from './lines.ts';

const same = (a: ReadonlySet<string>, b: ReadonlySet<string>) => a.size === b.size && [...a].every((one) => b.has(one));

const touches = (tr: Transaction) => {
  let found = false;
  tr.changes.iterChangedRanges((fromA, toA, fromB, toB) => {
    const lines = (doc: EditorState['doc'], from: number, to: number) => doc.sliceString(doc.lineAt(from).from, Math.min(doc.length, doc.lineAt(to).to + 400));
    found ||= lines(tr.startState.doc, fromA, toA).includes(']:') || lines(tr.newDoc, fromB, toB).includes(']:');
  });
  return found;
};

/** The names that some line gives an address to, for "[words][name]". */
const names = StateField.define<ReadonlySet<string>>({
  create: (state) => definitions(state.doc),
  update(old, tr) {
    if (!tr.docChanged || !touches(tr)) return old;
    const now = definitions(tr.newDoc);
    return same(old, now) ? old : now;
  },
});

const MOST = 600;
const kept = new WeakMap<ReadonlySet<string>, Map<string, Atom[]>>();

export function atomsOf(state: EditorState, flat: Flat): Atom[] {
  const known = state.field(names, false) ?? definitions(state.doc);
  let all = kept.get(known);
  if (!all) kept.set(known, (all = new Map()));
  const old = all.get(flat.text);
  if (old) return old;
  const defined: Defined = (label) => known.has(label);
  const atoms = read(flat.text, defined);
  if (all.size > MOST) all.clear();
  all.set(flat.text, atoms);
  return atoms;
}

export const reading: Extension = names;
