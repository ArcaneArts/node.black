// How a file is indented, found out from the file itself.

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
