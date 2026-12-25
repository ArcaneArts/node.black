// What part of a log is in sight, and where everything stands.
//
// Only some hundred thousand letters around what somebody looks at are here,
// however long the file is. The way to the start and to the end is guessed from
// how much room these take. While somebody scrolls, nothing that is in sight
// moves: what arrives above goes into the room that was guessed for it. The guess
// is put right once the hand rests.

import { type Line, type Row, rowsOf, widthOf } from './lines.ts';

/** How high one row is, in pixels. */
export const HIGH = 20;
/** Browsers stop at some height, and Safari first. */
const TALLEST = 8_000_000;
/** What is not here takes at least this much room, so it can be scrolled to. */
const LEAST = 4000;

export class Sight {
  /** The part that is here, in bytes, and how long all of it is. */
  from = 0;
  to = 0;
  size = 0;
  lines: Line[] = [];
  rows: Row[] = [];
  /** Where each row starts, counted from the first. One more for the end. */
  private tops: number[] = [0];
  /** Where the first row stands, how high everything is, and how far down it is
   * scrolled. */
  top = 0;
  all = 0;
  scrolled = 0;
  /** How high the window is, and how many letters go into one row of it. */
  high = 600;
  letters = 0;
  /** What was unfolded. */
  private open: { from: number; to: number }[] = [];
  /** How high a row really is, where that is not what was worked out. */
  private measured = new Map<number, number>();

  /** Whether the last row is in sight. */
  get atEnd(): boolean {
    return this.to >= this.size && this.scrolled + this.high >= this.all - HIGH / 2;
  }
  /** How high the rows that are here are together. */
  get body(): number {
    return this.tops.at(-1) ?? 0;
  }

  topOf(row: number): number {
    return this.top + (this.tops[row] ?? this.body);
  }
  /** The row at a height, or the nearest. */
  rowAt(y: number): number {
    let [low, high] = [0, this.rows.length - 1];
    while (low < high) {
      const middle = (low + high + 1) >> 1;
      if (this.topOf(middle) <= y) low = middle;
      else high = middle - 1;
    }
    return Math.max(0, low);
  }
  /** The row with this byte in it, also if it is folded away. */
  rowOf(byte: number): number {
    let [low, high] = [0, this.rows.length - 1];
    while (low < high) {
      const middle = (low + high + 1) >> 1;
      if ((this.rows[middle]?.line.at ?? 0) <= byte) low = middle;
      else high = middle - 1;
    }
    return Math.max(0, low);
  }

  /** The rows to draw: what is in sight and some more on both sides. */
  drawn(more = 400): { first: number; end: number } {
    if (this.rows.length === 0) return { first: 0, end: 0 };
    const first = this.rowAt(this.scrolled - more);
    return { first, end: Math.min(this.rows.length, this.rowAt(this.scrolled + this.high + more) + 1) };
  }

  /** What to bring, if anything: the part before, the part after, or another
   * place altogether. */
  wants(): 'before' | 'after' | { around: number } | null {
    if (this.size === 0) return null;
    const [above, below] = [this.scrolled - this.top, this.top + this.body - (this.scrolled + this.high)];
    const far = Math.max(this.high * 3, 2000);
    if (this.to === this.from || (above < -far && this.from > 0) || (below < -far && this.to < this.size)) return { around: this.byteAt(this.scrolled + this.high / 2) };
    if (above < this.high * 1.5 && this.from > 0) return 'before';
    if (below < this.high * 1.5 && this.to < this.size) return 'after';
    return null;
  }

  /** Which byte would stand at a height, by the guess. */
  byteAt(y: number): number {
    if (y < this.top) return Math.floor(this.from * Math.max(0, y / this.top));
    const end = this.top + this.body;
    if (y >= end) return Math.floor(this.to + (this.size - this.to) * Math.min(1, (y - end) / Math.max(1, this.all - end)));
    return this.rows[this.rowAt(y)]?.line.at ?? this.from;
  }

  /** How much room the parts take that are not here. */
  private guess(): { above: number; below: number } {
    const each = this.to > this.from ? this.body / (this.to - this.from) : 0.2;
    const [above, below] = [this.from * each, Math.max(0, this.size - this.to) * each];
    const less = Math.min(1, TALLEST / Math.max(1, above + below));
    return { above: this.from > 0 ? Math.max(LEAST, above * less) : 0, below: this.to < this.size ? Math.max(LEAST, below * less) : 0 };
  }

  /** Works everything out again. The row with `keep` stays where it is on the
   * screen, or where `y` says. */
  private lay(keep: number | null, y?: number): void {
    const old = keep === null ? undefined : (y ?? this.topOf(this.rowOf(keep)));
    this.rows = rowsOf(this.lines, (from, to) => this.open.some((one) => one.from < to && from < one.to));
    this.tops = [0];
    let at = 0;
    for (const row of this.rows) this.tops.push(at += this.heightOf(row));
    const { above, below } = this.guess();
    let top = old === undefined ? above : old - (this.tops[this.rowOf(keep ?? 0)] ?? 0);
    // No room left above, or some where nothing is. Then everything moves, and
    // the window with it.
    if (this.from === 0 || top < LEAST / 4) {
      this.scrolled += (this.from === 0 ? 0 : above) - top;
      top = this.from === 0 ? 0 : above;
    }
    this.top = top;
    const end = top + this.body;
    this.all = this.to >= this.size ? end : Math.max(end + LEAST, Math.min(Math.max(this.all, end + below), end + TALLEST));
  }

  private heightOf(row: Row): number {
    return this.measured.get(row.line.at) ?? (this.letters > 0 ? Math.max(1, Math.ceil((widthOf(row.line.text) + (row.line.cut ? 8 : 0)) / this.letters)) : 1) * HIGH;
  }

  /** What is at the top of the window, to keep it there. */
  private get held(): number | null {
    return this.rows[this.rowAt(this.scrolled)]?.line.at ?? null;
  }

  /** Only these lines from now on. The one with `byte` stands `y` below the top of
   * the window. */
  put(lines: Line[], byte: number, y: number): void {
    this.lines = lines;
    this.measured.clear();
    this.from = lines[0]?.at ?? 0;
    this.to = lines.at(-1)?.end ?? 0;
    this.all = 0;
    this.lay(null);
    this.scrolled = Math.max(0, this.topOf(this.rowOf(byte)) - y);
  }

  /** More, right before or after what is here. What is far from the window
   * goes. */
  add(lines: readonly Line[], most = 2_000_000): void {
    const first = lines[0];
    const last = lines.at(-1);
    if (!first || !last) return;
    const before = first.at < this.from;
    const held = this.held;
    // The last line may have had no end yet.
    const kept = before ? this.lines : this.lines.filter((line) => line.at < first.at);
    this.lines = before ? [...lines, ...kept] : [...kept, ...lines];
    const [low, high] = [this.byteAt(this.scrolled - this.high * 4), this.byteAt(this.scrolled + this.high * 5)];
    if (before) this.from = first.at;
    else this.to = last.end;
    this.lay(held);
    // Not in the middle of lines that are the same, or their number would
    // change.
    if (this.to - this.from <= most) return;
    const starts = this.rows.filter((row) => !row.line.goes);
    const edge = before ? starts.find((row) => row.line.at > high)?.line.at : starts.findLast((row) => row.line.at < low)?.line.at;
    if (edge === undefined || edge <= this.from || edge >= this.to) return;
    this.lines = this.lines.filter((line) => (before ? line.at < edge : line.at >= edge));
    [this.from, this.to] = [this.lines[0]?.at ?? 0, this.lines.at(-1)?.end ?? 0];
    this.lay(this.held ?? held);
  }

  /** Another line in the place of one, such as all of a long one. */
  swap(line: Line): void {
    this.lines = this.lines.map((one) => (one.at === line.at ? line : one));
    this.measured.delete(line.at);
    this.lay(this.held);
  }

  /** The file is this long by now. */
  grow(size: number): void {
    this.size = size;
    this.lay(this.held);
  }

  /** Another width, or wrapping on or off. */
  fit(high: number, letters: number): boolean {
    if (high === this.high && letters === this.letters) return false;
    this.high = high;
    if (letters !== this.letters) {
      this.letters = letters;
      this.measured.clear();
      this.all = 0;
      this.lay(this.held);
    }
    return true;
  }

  /** How high rows turned out to be. */
  measure(rows: Iterable<[at: number, high: number]>): boolean {
    let other = false;
    for (const [at, high] of rows) {
      const row = this.rows[this.rowOf(at)];
      if (row?.line.at !== at || Math.abs(this.heightOf(row) - high) < 1) continue;
      this.measured.set(at, high);
      other = true;
    }
    if (other) this.lay(this.held);
    return other;
  }

  /** Shows all of several lines that are the same, or one again. */
  fold({ line, fold }: Row): void {
    if (!fold) return;
    const at = this.topOf(this.rowOf(line.at));
    if (fold.open) this.open = this.open.filter((one) => one.to <= line.at || one.from >= fold.end);
    else this.open.push({ from: line.at, to: fold.end });
    this.lay(line.at, at);
  }

  /** Unfolds whatever has this byte in it, and gives its row. */
  unfold(byte: number): number {
    const row = this.rows[this.rowOf(byte)];
    if (row?.fold && !row.fold.open && byte >= row.line.end) this.fold(row);
    return this.rowOf(byte);
  }

  /** Puts the guess right. Only while nobody scrolls, because it moves the window
   * together with everything in it. */
  rest(): boolean {
    const { above, below } = this.guess();
    const off = above - this.top;
    const all = above + this.body + below;
    if (Math.abs(off) < this.high && Math.abs(all - this.all) < this.high) return false;
    this.top += off;
    this.scrolled += off;
    this.all = all;
    return true;
  }
}
