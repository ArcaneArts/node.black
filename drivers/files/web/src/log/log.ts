// A log somebody has open: brings the parts they look at, follows its end, and
// looks for words in all of it.

import { type Line, lineOf, linesIn } from './lines.ts';
import { HIGH, Sight } from './sight.ts';
import type { About, Source } from './source.ts';

/** How much is read at a time, and how much for one line at most. */
const PART = 96 << 10;
const LONGEST = 4 << 20;
/** How much the server looks through before it says how far it is. */
const LOOKS = 32 << 20;
/** More lines than anybody goes through one by one. */
const MOST = 100_000;
/** What is kept of the start and the end, to know the file again. */
const SAME = 1024;

export interface Looking {
  words: string;
  exact: boolean;
  /** Where the words are, in order, once for each line. */
  hits: readonly number[];
  /** Which one somebody is at. */
  at: number | null;
  /** From 0 to 1, how much was looked through. */
  done: number;
  /** There are more, and nobody counts them. */
  many: boolean;
  /** Something went wrong on the way, so some may be missing. */
  failed: boolean;
}

/** What happened to the file while it was open. */
export interface Changed {
  what: 'cut' | 'replaced';
  /** The one before is still shown, until they want the new one. */
  waits: boolean;
}

const equal = (a: Uint8Array, b: Uint8Array) => a.length === b.length && a.every((byte, i) => byte === b[i]);

export class Log {
  readonly sight = new Sight();
  /** Goes to the end whenever something new is there. */
  follows: boolean;
  about: About | null = null;
  looking: Looking | null = null;
  changed: Changed | null = null;
  /** The server cannot be reached, or said no. */
  wrong: unknown = null;
  /** The line somebody chose. */
  chosen: number | null = null;
  /** The window has to go where `sight` says. */
  moved = false;
  /** The rows that are drawn. */
  drew = { first: 0, end: 0 };
  /** Went up with every change, for whoever draws it. */
  seen = 0;

  private source: Source;
  private readonly year: number;
  private readonly tell: () => void;
  private readonly tells = new Set<() => void>();
  private stop = new AbortController();
  private busy = false;
  private again: ReturnType<typeof setTimeout> | undefined;
  private rested: ReturnType<typeof setTimeout> | undefined;
  private held = false;
  private stopLooking = new AbortController();
  private marks: { size: number; start: Uint8Array; end: Uint8Array } | null = null;
  private next: { source: Source; size: number } | null = null;
  /** How far the search has got, so it only goes on with what is new. */
  private lookedTo = 0;

  constructor(source: Source, { follows = true, year = new Date().getUTCFullYear() } = {}) {
    this.source = source;
    this.follows = follows;
    this.year = year;
    this.tell = () => {
      this.seen += 1;
      for (const one of this.tells) one();
    };
  }

  subscribe = (tell: () => void): (() => void) => {
    this.tells.add(tell);
    return () => this.tells.delete(tell);
  };

  close(): void {
    this.stop.abort();
    this.stopLooking.abort();
    clearTimeout(this.again);
    clearTimeout(this.rested);
  }

  /** Whether anything is known yet. */
  get opened(): boolean {
    return this.about !== null && (this.sight.lines.length > 0 || (this.about.done && this.sight.size === 0));
  }

  /** Finds out how long it is, and goes to the end. */
  async open(): Promise<void> {
    const { signal } = this.stop;
    const { source } = this;
    await this.trying(signal, async () => {
      if (source.size !== null) {
        this.about = { bytes: source.size, done: true, packed: null, wrong: null };
        await this.mark(source, source.size, signal);
        return this.longer(source.size);
      }
      for (;;) {
        const about = await source.about(signal);
        if (signal.aborted || source !== this.source) return;
        this.about = about;
        if (about.done) await this.mark(source, about.bytes, signal);
        this.longer(about.bytes);
        if (about.done) return;
      }
    });
  }

  /** Does something, and again if the server could not be reached. */
  private async trying(signal: AbortSignal, does: () => Promise<void>): Promise<void> {
    try {
      await does();
      if (!signal.aborted && this.wrong !== null) {
        this.wrong = null;
        this.tell();
      }
    } catch (e) {
      if (signal.aborted) return;
      this.wrong = e;
      this.tell();
      if (e instanceof Error && e.name === 'Unreachable') this.again = setTimeout(() => void this.trying(signal, does), 3000);
    }
  }

  private async mark(source: Source, size: number, signal: AbortSignal): Promise<void> {
    const [start, end] = await Promise.all([source.read(0, Math.min(SAME, size), signal), source.read(Math.max(0, size - SAME), size, signal)]);
    if (!signal.aborted && source === this.source) this.marks = { size, start, end };
  }

  private longer(size: number): void {
    this.sight.grow(size);
    if (this.follows || this.sight.lines.length === 0) this.sight.scrolled = Number.MAX_SAFE_INTEGER;
    this.tell();
    void this.bring();
    if (this.looking) void this.look();
  }

  /** There is another version of the file. It may be the same with more at its
   * end, or something else altogether. */
  async update(source: Source): Promise<void> {
    if (source.id === this.source.id && !this.next) return;
    const { signal } = this.stop;
    const { marks } = this;
    await this.trying(signal, async () => {
      let about: About = { bytes: source.size ?? 0, done: true, packed: null, wrong: null };
      if (source.size === null) do about = await source.about(signal); while (!about.done);
      const size = about.bytes;
      if (signal.aborted) return;
      const grew = marks !== null && size >= marks.size
        && equal(await source.read(0, marks.start.length, signal), marks.start)
        && equal(await source.read(marks.size - marks.end.length, marks.size, signal), marks.end);
      if (signal.aborted) return;
      if (grew || marks === null) {
        this.source = source;
        this.about = about;
        this.next = null;
        await this.mark(source, size, signal);
        return this.longer(size);
      }
      const start = await source.read(0, Math.min(marks.start.length, size), signal);
      const what = size < marks.size && equal(start, marks.start.subarray(0, start.length)) ? 'cut' : 'replaced';
      this.next = { source, size };
      this.changed = { what, waits: !this.follows && source.size !== null };
      this.about = about;
      if (this.changed.waits) this.tell();
      else this.showNew();
    });
  }

  /** Shows the new file in place of the one that was replaced. */
  showNew(): void {
    if (!this.next) return;
    const { source, size } = this.next;
    this.next = null;
    this.source = source;
    this.changed = this.changed && { ...this.changed, waits: false };
    this.stop.abort();
    this.stop = new AbortController();
    this.busy = false;
    this.chosen = null;
    this.sight.put([], 0, 0);
    this.lookedTo = 0;
    if (this.looking) this.looking = { ...this.looking, hits: [], at: null, done: 0, many: false, failed: false };
    this.follows = true;
    const { signal } = this.stop;
    void this.trying(signal, async () => {
      await this.mark(source, size, signal);
      this.longer(size);
    });
  }
  /** Somebody has read what happened to the file. */
  noted(): void {
    this.changed = null;
    this.tell();
  }

  /** Brings what is missing around the window, one part after the other. */
  private async bring(): Promise<void> {
    if (this.busy) return;
    this.busy = true;
    const { signal } = this.stop;
    const { source, sight } = this;
    await this.trying(signal, async () => {
      for (;;) {
        const wants = sight.wants();
        if (wants === null || signal.aborted) break;
        if (wants === 'before') sight.add(await this.linesBefore(source, sight.from, signal));
        else if (wants === 'after') sight.add(await this.linesAfter(source, sight.to, signal));
        else await this.goThere(source, wants.around, sight.high / 2, signal);
        if (signal.aborted) return;
        this.arrived();
        // Where the hand is by now may be somewhere else.
        await new Promise((resolve) => setTimeout(resolve));
      }
    });
    if (!signal.aborted) this.busy = false;
  }

  private arrived(): void {
    const { sight } = this;
    if (this.follows) sight.scrolled = Math.max(0, sight.all - sight.high);
    else sight.scrolled = Math.max(0, Math.min(sight.scrolled, sight.all - sight.high));
    this.moved = true;
    this.tell();
  }

  private async goThere(source: Source, byte: number, y: number, signal: AbortSignal): Promise<void> {
    const at = Math.max(0, Math.min(byte, this.sight.size - 1));
    const end = Math.min(this.sight.size, at + PART / 2);
    // To the end of the line that is there, and then back.
    const after = await this.linesAfter(source, at, signal, end - at);
    const middle = after[0]?.at ?? at;
    const before = middle > 0 ? await this.linesBefore(source, middle, signal) : [];
    if (signal.aborted) return;
    // Neither knows whether a line starts at `at`. The part before does.
    const last = before.at(-1);
    const first = after[0];
    let lines = [...before, ...after];
    if (last && first && last.end === first.at) {
      const joined = await source.read(last.at, Math.min(first.end, last.at + LONGEST), signal);
      if (!joined.subarray(0, last.end - last.at).includes(10)) lines = [...before.slice(0, -1), lineOf(joined, last.at, first.end, this.year), ...after.slice(1)];
    }
    if (!signal.aborted) this.sight.put(lines, byte, y);
  }

  /** The lines that end at `to`, which is where a line starts. */
  private async linesBefore(source: Source, to: number, signal: AbortSignal): Promise<Line[]> {
    for (let long = PART; ; long *= 4) {
      const from = Math.max(0, to - long);
      const bytes = await source.read(from, to, signal);
      if (from === 0) return linesIn(bytes, 0, this.year);
      const start = bytes.subarray(0, -1).indexOf(10) + 1;
      // A line longer than all of this is cut into pieces.
      if (start === 0 && long < LONGEST) continue;
      return linesIn(bytes.subarray(start), from + start, this.year);
    }
  }

  /** The lines from `from` on, where a line starts. */
  private async linesAfter(source: Source, from: number, signal: AbortSignal, first = PART): Promise<Line[]> {
    for (let long = Math.max(first, 1024); ; long *= 4) {
      const to = Math.min(this.sight.size, from + long);
      const bytes = await source.read(from, to, signal);
      if (to === this.sight.size) return linesIn(bytes, from, this.year);
      const end = bytes.lastIndexOf(10) + 1;
      if (end === 0 && long < LONGEST) continue;
      return linesIn(end === 0 ? bytes : bytes.subarray(0, end), from, this.year);
    }
  }

  /** They scrolled to here themselves. */
  scroll(to: number): void {
    const { sight } = this;
    if (Math.abs(to - sight.scrolled) < 1) return;
    const up = to < sight.scrolled;
    sight.scrolled = to;
    if (up && this.follows && !sight.atEnd) {
      this.follows = false;
      this.tell();
    } else {
      const now = sight.drawn(120);
      if (now.first < this.drew.first || now.end > this.drew.end) this.tell();
    }
    void this.bring();
    this.rest();
  }
  /** A finger is on it, or was lifted. */
  hold(on: boolean): void {
    this.held = on;
    if (!on) this.rest();
  }
  private rest(): void {
    clearTimeout(this.rested);
    this.rested = setTimeout(() => {
      if (this.held || this.busy) return this.rest();
      if (!this.sight.rest()) return;
      this.moved = true;
      this.tell();
    }, 250);
  }

  fit(high: number, letters: number): void {
    const { sight } = this;
    if (!sight.fit(high, letters)) return;
    if (this.follows) sight.scrolled = Math.max(0, sight.all - sight.high);
    this.moved = true;
    this.tell();
    void this.bring();
  }
  measure(rows: Iterable<[number, number]>): void {
    if (!this.sight.measure(rows)) return;
    if (this.follows) this.sight.scrolled = Math.max(0, this.sight.all - this.sight.high);
    this.moved = true;
    this.tell();
  }

  follow(on: boolean): void {
    this.follows = on;
    if (on) this.toEnd();
    else this.tell();
  }
  toEnd(): void {
    const { sight } = this;
    // From far away, nobody waits for what lies between.
    sight.scrolled = Math.max(0, sight.all - sight.high);
    if (sight.to < sight.size) sight.scrolled = Number.MAX_SAFE_INTEGER;
    this.moved = sight.to >= sight.size;
    this.tell();
    void this.bring();
  }
  toStart(): void {
    this.follows = false;
    if (this.sight.from === 0) {
      this.sight.scrolled = 0;
      this.moved = true;
      this.tell();
    } else void this.go(0);
  }

  choose(at: number | null): void {
    this.chosen = at === this.chosen ? null : at;
    this.tell();
  }
  fold(row: number): void {
    const one = this.sight.rows[row];
    if (!one) return;
    this.follows = this.follows && this.sight.atEnd && one.fold?.open === true;
    this.sight.fold(one);
    this.moved = true;
    this.tell();
    void this.bring();
  }

  /** All of a line that was cut, or a good part more of it. */
  async whole(line: Line): Promise<void> {
    const { signal } = this.stop;
    const more = Math.min(line.text.length * 8, 200_000);
    await this.trying(signal, async () => {
      const bytes = await this.source.read(line.at, Math.min(line.end, line.at + more * 4), signal);
      if (signal.aborted) return;
      this.sight.swap(lineOf(bytes, line.at, line.end, this.year, more));
      this.moved = true;
      this.tell();
    });
  }

  /** Shows the line with this byte in it, in the middle of the window. */
  async go(byte: number): Promise<void> {
    this.follows = false;
    const { sight, source } = this;
    const { signal } = this.stop;
    if (byte < sight.from || byte >= sight.to) await this.trying(signal, () => this.goThere(source, byte, sight.high / 2, signal));
    if (signal.aborted) return;
    const row = sight.unfold(byte);
    const [top, high] = [sight.topOf(row), sight.topOf(row + 1) - sight.topOf(row)];
    const seen = top >= sight.scrolled + HIGH && top + Math.min(high, sight.high / 2) <= sight.scrolled + sight.high - HIGH * 2;
    if (!seen) sight.scrolled = Math.max(0, Math.min(top - sight.high / 2 + HIGH, sight.all - sight.high));
    this.moved = true;
    this.tell();
    void this.bring();
  }

  /** Shows the first line that was written at a time or after it. `at` is the same
   * kind of time that the log has. False if it does not say when. */
  async goToTime(at: (lacks: 'day' | 'start' | undefined, zoned: boolean) => number | undefined): Promise<boolean> {
    const { source } = this;
    const { signal } = this.stop;
    let [low, high] = [0, this.sight.size];
    let found: number | null = null;
    const first = async (from: number, to: number): Promise<{ at: number; after: boolean } | null> => {
      const lines = await this.linesAfter(source, from, signal, 16 << 10);
      for (const line of lines.slice(from === 0 ? 0 : 1)) {
        if (line.at >= to) return null;
        const wanted = line.when && at(line.when.lacks, line.when.zoned);
        if (line.when && wanted !== undefined) return { at: line.at, after: line.when.at >= wanted };
      }
      return null;
    };
    let timed = false;
    await this.trying(signal, async () => {
      while (high - low > 1) {
        const middle = low + Math.floor((high - low) / 2);
        // Near the end line by line.
        const from = high - low < 32 << 10 ? low : middle;
        if (from === low) {
          for (const line of await this.linesAfter(source, low, signal, high - low + 1024)) {
            if (line.at > high) break;
            const wanted = line.when && at(line.when.lacks, line.when.zoned);
            if (!line.when || wanted === undefined || (low > 0 && line.at === low)) continue;
            timed = true;
            if (line.when.at >= wanted) {
              found = line.at;
              break;
            }
          }
          break;
        }
        const one = await first(middle, high);
        if (signal.aborted) return;
        if (one) timed = true;
        if (one?.after) [high, found] = [Math.max(middle, low + 1), one.at];
        else if (one) low = one.at;
        // Nothing with a time from here on.
        else high = middle;
      }
    });
    if (signal.aborted || !timed) return false;
    await this.go(found ?? Math.max(0, this.sight.size - 1));
    this.chosen = found ?? this.sight.rows.at(-1)?.line.at ?? null;
    this.tell();
    return true;
  }

  /** Looks for words in all of it, the end first, because that is where people
   * are. No words end it. */
  search(words: string, exact = false): void {
    this.stopLooking.abort();
    this.stopLooking = new AbortController();
    this.lookedTo = 0;
    this.looking = words === '' ? null : { words, exact, hits: [], at: null, done: 0, many: false, failed: false };
    this.tell();
    if (this.looking) void this.look();
  }

  private async look(): Promise<void> {
    const { signal } = this.stopLooking;
    const { source } = this;
    const [from, size] = [this.lookedTo, this.sight.size];
    if (!this.looking || from === size) return;
    this.lookedTo = size;
    const { words, exact } = this.looking;
    // The last line may have grown, and with it what is in it.
    const start = Math.max(0, from - PART);
    const old = this.looking.hits;
    const known = new Set(old.slice(old.findIndex((hit) => hit >= start)));
    let hits: number[] = [];
    const say = (looked: number, many = false) => {
      if (!this.looking || signal.aborted) return;
      const chosen = this.looking.at === null ? undefined : this.looking.hits[this.looking.at];
      const all = hits.length === 0 ? old : [...old, ...hits].sort((a, b) => a - b);
      this.looking = { ...this.looking, hits: all, at: chosen === undefined ? null : all.indexOf(chosen), done: Math.min(1, looked), many, failed: false };
      if (this.looking.at === null && all.length > 0) this.nearest();
      else this.tell();
    };
    try {
      for (let to = size; to > start;) {
        const begin = Math.max(start, to - LOOKS);
        const part: number[] = [];
        for (let at = begin; at < to;) {
          const found = await source.find(at, to, words, exact, signal);
          if (signal.aborted) return;
          for (const hit of found.hits) if (!known.has(hit)) part.push(hit);
          if (found.looked <= at) break;
          at = found.looked;
        }
        hits = [...part, ...hits];
        to = begin;
        if (hits.length >= MOST) return say(1, true);
        say(from > 0 ? 1 - (to - start) / size : (size - to) / size);
      }
      say(1);
    } catch (e) {
      if (signal.aborted) return;
      this.lookedTo = from;
      if (this.looking) this.looking = { ...this.looking, failed: true };
      this.tell();
      if (e instanceof Error && e.name === 'Unreachable') setTimeout(() => !signal.aborted && void this.look(), 3000);
    }
  }

  /** The last one that is in sight or above it, or else the first below. */
  private nearest(): void {
    const { looking, sight } = this;
    if (!looking) return;
    const end = sight.rows[sight.rowAt(sight.scrolled + sight.high)]?.line.end ?? sight.size;
    let at = looking.hits.findLastIndex((hit) => hit < end);
    if (at < 0) {
      // There may be one above that was not found yet.
      if (looking.done < 1) return this.tell();
      at = 0;
    }
    this.looking = { ...looking, at };
    this.tell();
    void this.go(looking.hits[at] ?? 0);
  }

  /** The next line with the words, or the one before. Around at the ends. */
  step(by: 1 | -1): void {
    const { looking } = this;
    if (!looking || looking.hits.length === 0) return;
    const at = looking.at === null ? 0 : (looking.at + by + looking.hits.length) % looking.hits.length;
    this.looking = { ...looking, at };
    this.tell();
    void this.go(looking.hits[at] ?? 0);
  }

  /** When the first line in sight was written, to start from. */
  get time(): number | null {
    const { sight } = this;
    for (const row of sight.rows.slice(sight.rowAt(sight.scrolled))) if (row.line.when) return row.line.when.lacks ? null : row.line.when.at;
    return null;
  }
  /** Whether lines say when they were written. */
  get timed(): boolean {
    return this.sight.rows.some((row) => row.line.when !== undefined && row.line.when.lacks !== 'start');
  }
}
