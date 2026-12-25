// Two people changed one text at the same moment. If they changed different
// lines, both changes go in.

import { type ChangeSet, Text } from '@codemirror/state';
import { between } from './between.ts';

/** The lines somebody changed, as places in the text from before. */
function lines(text: string, changes: ChangeSet): [number, number][] {
  const out: [number, number][] = [];
  changes.iterChangedRanges((from, to) => {
    const end = text.indexOf('\n', to);
    out.push([text.lastIndexOf('\n', from - 1) + 1, end < 0 ? text.length : end]);
  });
  return out;
}

/** Both changes in one text, or null if they are about the same line. */
export function weave(before: string, mine: string, theirs: string): string | null {
  const [a, b] = [between(before, mine), between(before, theirs)];
  const others = lines(before, b);
  if (lines(before, a).some(([from, to]) => others.some(([start, end]) => from <= end && start <= to))) return null;
  return a.compose(b.map(a)).apply(Text.of(before.split('\n'))).toString();
}
