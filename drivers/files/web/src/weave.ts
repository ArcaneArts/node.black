// Two people changed one text at the same moment. If they changed different
// lines, both changes go in.

import { diff } from '@codemirror/merge';
import { ChangeSet, Text } from '@codemirror/state';

interface Cut {
  from: number;
  to: number;
  insert: string;
}
const cuts = (before: string, after: string): Cut[] => diff(before, after, { scanLimit: 500, timeout: 200 }).map(({ fromA, toA, fromB, toB }) => ({ from: fromA, to: toA, insert: after.slice(fromB, toB) }));

/** The lines somebody changed, as places in the text from before. */
const lines = (text: string, all: readonly Cut[]) => all.map(({ from, to }) => {
  const end = text.indexOf('\n', to);
  return [text.lastIndexOf('\n', from - 1) + 1, end < 0 ? text.length : end] as const;
});

/** Both changes in one text, or null if they are about the same line. */
export function weave(before: string, mine: string, theirs: string): string | null {
  const [a, b] = [cuts(before, mine), cuts(before, theirs)];
  const others = lines(before, b);
  if (lines(before, a).some(([from, to]) => others.some(([start, end]) => from <= end && start <= to))) return null;
  const [first, second] = [a, b].map((all) => ChangeSet.of(all, before.length, '\n')) as [ChangeSet, ChangeSet];
  return first.compose(second.map(first)).apply(Text.of(before.split('\n'))).toString();
}
