// What becomes of many times: the usual one, the slowest, and a table.

/** How long something may take before somebody notices, in milliseconds: what
 * they press, and opening something large. */
export const LIMITS = { press: 100, open: 1000 } as const;
export type Limit = keyof typeof LIMITS;

export interface Row {
  what: string;
  /** Of what size. A time without it says nothing. */
  size: string;
  who: string;
  limit: Limit;
  /** Right after a start, with nothing in the memory of the computer. */
  first?: number;
  /** Once it was done before. */
  times: number[];
  /** Why it has no times. */
  failed?: string;
}

/** The time that this share of them are not slower than, from 0 to 1. */
export function at(times: readonly number[], share: number): number | undefined {
  const sorted = [...times].sort((a, b) => a - b);
  return sorted[Math.max(0, Math.ceil(sorted.length * share) - 1)];
}

export function shown(ms: number | undefined): string {
  if (ms === undefined) return '';
  if (ms >= 10_000) return `${Math.round(ms / 1000)} s`;
  if (ms >= 1000) return `${(ms / 1000).toFixed(1)} s`;
  return ms >= 10 ? `${Math.round(ms)} ms` : `${ms.toFixed(1)} ms`;
}

/** How many times longer than anybody would like. */
export function over(row: Row): number {
  const worst = Math.max(at(row.times, 0.5) ?? 0, (row.first ?? 0) / 2);
  return worst / LIMITS[row.limit];
}

export function table(rows: readonly Row[]): string {
  const lines = rows.map((row) => {
    if (row.failed !== undefined) return `| ${row.what} | ${row.size} | ${row.who} | | failed: ${row.failed.replaceAll('|', '/').slice(0, 200)} | | | |`;
    const by = over(row);
    const mark = by > 3 ? '**much too slow**' : by > 1 ? 'too slow' : '';
    const few = row.times.length < 100 ? `of ${row.times.length}` : '';
    return `| ${row.what} | ${row.size} | ${row.who} | ${shown(row.first)} | ${shown(at(row.times, 0.5))} | ${shown(at(row.times, 0.99))} | ${few} | ${mark} |`;
  });
  return ['| What | Size | Who | First time | Usual | Slowest 1% | | |', '| --- | --- | --- | --- | --- | --- | --- | --- |', ...lines].join('\n');
}
