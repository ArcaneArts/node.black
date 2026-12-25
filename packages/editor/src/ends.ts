// Lines that end differently from the rest of their file. The places move along
// while the text changes, and undo brings them back.

import { invertedEffects } from '@codemirror/commands';
import { type EditorState, type Extension, RangeSet, RangeSetBuilder, RangeValue, StateEffect, StateField } from '@codemirror/state';
import type { Kept, LineEnd } from './bytes.ts';

class End extends RangeValue {
  // Gone once its line break is gone.
  override startSide = 1;
  override endSide = -1;
  readonly end: LineEnd;
  constructor(end: LineEnd) {
    super();
    this.end = end;
  }
  override eq(other: RangeValue): boolean {
    return other instanceof End && other.end === this.end;
  }
}

const bringBack = StateEffect.define<{ at: number; end: LineEnd }[]>({
  map: (all, changes) => all.map(({ at, end }) => ({ at: changes.mapPos(at), end })),
});

const oddEnds = StateField.define<RangeSet<End>>({
  create: () => RangeSet.empty,
  update(ends, tr) {
    let next = tr.docChanged ? ends.map(tr.changes) : ends;
    for (const effect of tr.effects) {
      if (!effect.is(bringBack)) continue;
      const length = tr.state.doc.length;
      const add = effect.value.filter(({ at }) => at < length).map(({ at, end }) => new End(end).range(at, at + 1));
      next = next.update({ add, sort: true });
    }
    return next;
  },
});

const undoable = invertedEffects.of((tr) => {
  const lost: { at: number; end: LineEnd }[] = [];
  const ends = tr.startState.field(oddEnds);
  if (ends.size === 0) return [];
  tr.changes.iterChangedRanges((from, to) => {
    ends.between(from, to, (at, after, value) => {
      if (at >= from && after <= to) lost.push({ at, end: value.end });
    });
  });
  return lost.length > 0 ? [bringBack.of(lost)] : [];
});

export function keepEnds(odd: Kept['odd']): Extension {
  const builder = new RangeSetBuilder<End>();
  for (const { at, end } of odd) builder.add(at, at + 1, new End(end));
  const start = builder.finish();
  return [oddEnds.init(() => start), undoable];
}

export function oddEndsOf(state: EditorState): Kept['odd'] {
  const out: Kept['odd'] = [];
  const cursor = state.field(oddEnds).iter();
  for (; cursor.value; cursor.next()) out.push({ at: cursor.from, end: cursor.value.end });
  return out;
}
