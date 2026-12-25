// What a grid needs to know about a table: how wide its columns are, and which
// cells are in view.

/** A page of a table, as the server gives it. */
export interface Sheet {
  /** The names of all sheets. A CSV has none. */
  sheets: string[];
  /** The first row says what the columns are. */
  head: boolean;
  columns: number;
  total: number;
  /** Rows or columns are missing, because there are too many. */
  cut: boolean;
  rows: string[][];
}

export function sheetOf(text: string | null | undefined): Sheet | undefined {
  try {
    const it = JSON.parse(text ?? '') as Partial<Sheet>;
    return Array.isArray(it.rows) ? (it as Sheet) : undefined;
  } catch {
    return undefined;
  }
}

export interface Column {
  letters: string;
  name: string;
  left: number;
  width: number;
  /** Numbers stand on the right, so their digits line up. */
  numbers: boolean;
}

/** How many rows the server is asked for at a time. */
export const PAGE = 100;
export const HIGH = 32;
/** Browsers stop at some height. Past this, scrolling goes through a table
 * faster than it looks. */
const TALLEST = 12_000_000;

/** `A` to `Z`, then `AA`: how people name a column. */
export function lettersOf(column: number): string {
  let out = '';
  for (let rest = column + 1; rest > 0; rest = Math.floor((rest - 1) / 26)) out = String.fromCharCode(65 + ((rest - 1) % 26)) + out;
  return out;
}

const NUMBER = /^[-+(]?\s?\p{Sc}?\s?\d[\d.,'\s]*(?:e[-+]?\d+)?\s?[%\p{Sc}]?\)?$/iu;
/** Letters of Chinese, Japanese and Korean are twice as wide. */
const WIDE = /[\u1100-\u115f\u2e80-\ua4cf\uac00-\ud7a3\uf900-\ufaff\uff00-\uff60]/g;
const lengthOf = (text: string) => text.length + (text.match(WIDE)?.length ?? 0);

/** The columns, as wide as what stands in the first rows. */
export function columnsOf({ rows, head, columns }: Sheet): Column[] {
  const body = head ? rows.slice(1) : rows;
  let left = 0;
  return Array.from({ length: columns }, (_, i) => {
    const cells = body.map((row) => row[i]?.trim() ?? '').filter(Boolean);
    const name = head ? (rows[0]?.[i] ?? '') : '';
    const longest = Math.max(lengthOf(name), ...cells.map((text) => lengthOf(text.split('\n', 1)[0] ?? '')));
    const width = Math.round(Math.min(340, Math.max(64, longest * 7.6 + 26)));
    const column = { letters: lettersOf(i), name, left, width, numbers: cells.length > 0 && cells.filter((text) => NUMBER.test(text)).length >= cells.length * 0.8 };
    left += width;
    return column;
  });
}

/** The first column in view and the one after the last. */
export function columnsIn(columns: readonly Column[], from: number, wide: number): [number, number] {
  const first = columns.findIndex(({ left, width }) => left + width > from);
  if (first < 0) return [0, 0];
  const end = columns.findIndex(({ left }) => left >= from + wide);
  return [first, end < 0 ? columns.length : end];
}

export interface Rows {
  first: number;
  end: number;
  /** Where the first one stands. */
  top: number;
  /** How high all of it is. */
  height: number;
}

/** The rows in view, when it is scrolled to `at`. */
export function rowsIn(count: number, at: number, high: number): Rows {
  const real = count * HIGH;
  const height = Math.min(real, TALLEST);
  // Both ends stay where they are.
  const faster = height > high ? (real - high) / (height - high) : 1;
  const from = Math.max(0, Math.min(at, height - high)) * faster;
  const first = Math.max(0, Math.floor(from / HIGH) - 4);
  return { first, end: Math.min(count, Math.ceil((from + high) / HIGH) + 4), top: Math.max(0, Math.min(at, height - high)) - from + first * HIGH, height };
}

/** Where to scroll to, so that a row is in view. */
export function scrollFor(count: number, row: number, at: number, high: number): number {
  const real = count * HIGH;
  const height = Math.min(real, TALLEST);
  const faster = height > high ? (real - high) / (height - high) : 1;
  const from = at * faster;
  if (row * HIGH < from) return (row * HIGH) / faster;
  if ((row + 1) * HIGH > from + high) return ((row + 1) * HIGH - high) / faster;
  return at;
}
