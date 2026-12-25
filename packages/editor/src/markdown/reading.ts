// Reading a paragraph takes a moment, and most of them did not change since the
// last key. So what was read is kept for a while.

import type { EditorState } from '@codemirror/state';
import { type Atom, type Defined, read } from './inline.ts';
import { type Flat, namesIn } from './lines.ts';
import type { Addresses } from './outline.ts';

const MOST = 600;
const kept = new WeakMap<Addresses, Map<string, Atom[]>>();

export function atomsOf(state: EditorState, flat: Flat): Atom[] {
  const known = namesIn(state);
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
