// What one version changed, down to the word. Good enough for a draft.

export interface Line {
  text: string;
  /** Parts that are new, as places in the text. */
  fresh: [from: number, to: number][];
  /** Words that were here before. */
  cut: { at: number; text: string }[];
  /** The whole line was taken out. */
  gone?: true;
}

export const linesOf = (text: string): string[] => text.split('\n').filter((line) => line.trim() !== '');

/** The longest list both have in common, as pairs of places. */
function common<T>(a: T[], b: T[]): [number, number][] {
  const table = Array.from({ length: a.length + 1 }, () => new Uint16Array(b.length + 1));
  const at = (i: number, j: number) => table[i]?.[j] ?? 0;
  for (let i = a.length - 1; i >= 0; i--) {
    const row = table[i];
    if (!row) continue;
    for (let j = b.length - 1; j >= 0; j--) row[j] = a[i] === b[j] ? at(i + 1, j + 1) + 1 : Math.max(at(i + 1, j), at(i, j + 1));
  }
  const out: [number, number][] = [];
  for (let i = 0, j = 0; i < a.length && j < b.length;) {
    if (a[i] === b[j]) out.push([i++, j++]);
    else if (at(i + 1, j) >= at(i, j + 1)) i++;
    else j++;
  }
  return out;
}

const wordsOf = (line: string) => line.match(/\s*\S+/g) ?? [];
const bare = (words: string[]) => words.map((word) => word.trim());

function compare(before: string, after: string): Line & { alike: number } {
  const a = wordsOf(before);
  const b = wordsOf(after);
  const kept = common(bare(a), bare(b));
  const starts: number[] = [];
  let length = 0;
  for (const word of b) {
    starts.push(length);
    length += word.length;
  }
  const line: Line = { text: after, fresh: [], cut: [] };
  let i = 0;
  let j = 0;
  for (const [x, y] of [...kept, [a.length, b.length] as const]) {
    if (x > i) line.cut.push({ at: starts[j] ?? length, text: a.slice(i, x).join('') });
    if (y > j) {
      const first = b[j] ?? '';
      line.fresh.push([(starts[j] ?? 0) + first.length - first.trimStart().length, starts[y] ?? length]);
    }
    i = x + 1;
    j = y + 1;
  }
  return { ...line, alike: kept.length / Math.max(1, Math.min(a.length, b.length)) };
}

export function changes(before: string, after: string): Line[] {
  const a = linesOf(before);
  const b = linesOf(after);
  const out: Line[] = [];
  let i = 0;
  let j = 0;
  for (const [x, y] of [...common(a, b), [a.length, b.length] as const]) {
    const old = a.slice(i, x);
    const lose = (many: number) => {
      for (const text of old.splice(0, many)) out.push({ text, fresh: [], cut: [], gone: true });
    };
    const twin = (text: string) => old.findIndex((one) => one[0] === text[0] && compare(one, text).alike >= 0.6);
    const added = b.slice(j, y);
    if (!added.some((text) => twin(text) >= 0)) lose(old.length);
    for (const text of added) {
      const at = twin(text);
      if (at > 0) lose(at);
      const [match] = at >= 0 ? old.splice(0, 1) : [];
      out.push(match === undefined ? { text, fresh: [[0, text.length]], cut: [] } : compare(match, text));
    }
    lose(old.length);
    const same = b[y];
    if (same !== undefined) out.push({ text: same, fresh: [], cut: [] });
    i = x + 1;
    j = y + 1;
  }
  return out;
}

export const plain = (text: string): Line[] => linesOf(text).map((line) => ({ text: line, fresh: [], cut: [] }));
