// How a file is indented, found out from the file itself.

import { indentService, language, syntaxTree } from '@codemirror/language';
import { countColumn, type Extension } from '@codemirror/state';

export interface Indent {
  /** What one step is: a tab or some spaces. */
  unit: string;
  /** How wide a tab is drawn. */
  tab: number;
}

/** Looks at how much deeper each line is than the one before it. */
export function indentOf(text: string, fallback: Indent = { unit: '  ', tab: 4 }): Indent {
  const steps = new Map<number, number>();
  let tabs = 0;
  let spaced = 0;
  let before = 0;
  let seen = 0;
  for (const found of text.slice(0, 400_000).matchAll(/^([ \t]*)(\S)/gm)) {
    const lead = found[1] ?? '';
    // Comments like " * this" are not indentation.
    if (found[2] === '*') continue;
    if (++seen > 4000) break;
    if (lead.startsWith('\t')) {
      tabs += 1;
      before = 0;
      continue;
    }
    const step = lead.length - before;
    before = lead.length;
    if (lead.length > 0) spaced += 1;
    if (step >= 2 && step <= 8) steps.set(step, (steps.get(step) ?? 0) + 1);
  }
  if (tabs > spaced) return { unit: '\t', tab: fallback.tab };
  const [best] = [...steps].sort((a, b) => b[1] - a[1] || a[0] - b[0]);
  return best ? { unit: ' '.repeat(best[0]), tab: fallback.tab } : fallback;
}

/** A language says how deep a line is. It takes a moment to load and to read the
 * file, and some have none. Until then an open bracket at the end of a line makes
 * the next one deeper, and a closing one ends that. */
export const byBrackets: Extension = indentService.of(({ state, unit }, at) => {
  if (state.facet(language) && syntaxTree(state).length >= at) return undefined;
  let line = state.doc.lineAt(at);
  const after = line.text.slice(at - line.from);
  // What it follows: the first half of this line when it is being broken.
  let before = line.text.slice(0, at - line.from);
  while (!before.trim() && line.number > 1) {
    line = state.doc.line(line.number - 1);
    before = line.text;
  }
  const deep = countColumn(/^\s*/.exec(before)?.[0] ?? '', state.tabSize);
  if (/[([{]\s*$/.test(before)) return deep + (/^\s*[)\]}]/.test(after) && at === state.doc.lineAt(at).from ? 0 : unit);
  return Math.max(0, deep - (/^\s*[)\]}]/.test(after) ? unit : 0));
});
