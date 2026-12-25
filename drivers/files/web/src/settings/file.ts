// The values in a text that others may be typing in at the same moment. Every
// value keeps its ID while the text around it changes, so nobody types into
// something else because a line came before it.

import type { Broken, Changed, Format, New, Settings, Value } from '@node-black/settings';

/** How places in a text moved. */
export interface Moves {
  mapPos: (at: number, side?: number) => number;
}

/** The text. The editor is one. */
export interface Source {
  readonly text: string;
  /** False if nobody may write now. */
  put: (puts: readonly { from: number; to: number; insert: string }[]) => boolean;
  follow: (tell: (moves: Moves) => void) => () => void;
}

export type Wrong = { how: 'broken'; broken: Broken } | { how: 'large'; many: number };

/** Longer than this for reading it, and it waits until nobody types. */
const QUICK = 8;
const REST = 150;

export class SettingsFile {
  /** From the last time it could be read. The first is the whole file. */
  values: readonly Value[] = [];
  ids: readonly string[] = [];
  /** Why it cannot be read as it is right now. */
  wrong: Wrong | null = null;
  /** Another number after every change of what is above. */
  version = 0;
  private readonly settings: Settings;
  readonly format: Format;
  private readonly source: Source | string;
  private readonly tells = new Set<() => void>();
  /** Where each value begins now, if something before it stays there or moves. */
  private places: [Float64Array, Float64Array] = [new Float64Array(), new Float64Array()];
  private depths: readonly number[] = [];
  /** The IDs after a change made here, which is known for sure. */
  private known: readonly string[] | null = null;
  private next = 0;
  private stale = true;
  private took = 0;
  private timer: ReturnType<typeof setTimeout> | undefined;
  private stop = () => {};

  constructor(settings: Settings, format: Format, source: Source | string) {
    this.settings = settings;
    this.format = format;
    this.source = source;
    this.look();
  }

  get text(): string {
    return typeof this.source === 'string' ? this.source : this.source.text;
  }

  /** Follows the text until it is told to stop. */
  start(): () => void {
    if (typeof this.source === 'string') return () => {};
    if (this.stale) this.look();
    this.stop = this.source.follow((moves) => this.moved(moves));
    // It may have changed since it was read.
    this.look();
    return () => {
      clearTimeout(this.timer);
      this.stop();
      this.stale = true;
    };
  }

  readonly subscribe = (tell: () => void): (() => void) => {
    this.tells.add(tell);
    return () => this.tells.delete(tell);
  };

  private moved(moves: Moves): void {
    this.stale = true;
    for (const side of [0, 1] as const) this.places[side] = this.places[side].map((at) => moves.mapPos(at, side === 0 ? -1 : 1));
    clearTimeout(this.timer);
    this.timer = setTimeout(() => this.look(), this.took < QUICK ? 0 : REST);
  }

  /** Reads the text as it is now. */
  look(): void {
    clearTimeout(this.timer);
    this.stale = false;
    const start = performance.now();
    const found = this.settings.read(this.text, this.format);
    const known = this.known;
    this.known = null;
    if (found.how === 'read') {
      const depths: number[] = [];
      found.values.forEach((one, i) => depths.push(i === 0 ? 0 : (depths[one.parent] ?? 0) + 1));
      this.ids = known?.length === found.values.length ? known : this.again(found.values, depths);
      this.values = found.values;
      this.depths = depths;
      this.places = [Float64Array.from(found.values, ({ at }) => at), Float64Array.from(found.values, ({ at }) => at)];
      this.wrong = null;
    } else this.wrong = found;
    this.took = performance.now() - start;
    this.version += 1;
    for (const tell of this.tells) tell();
  }

  /** The IDs of before, by where things are now. */
  private again(values: readonly Value[], depths: readonly number[]): string[] {
    const key = (at: number, depth: number) => at * 1024 + Math.min(depth, 1023);
    const [stayed, moved] = this.places.map((places) => new Map(this.ids.map((id, i) => [key(places[i] ?? 0, this.depths[i] ?? 0), id])));
    const used = new Set<string>();
    const find = (from: Map<number, string> | undefined, at: number, depth: number): string | undefined => {
      const id = from?.get(key(at, depth));
      if (id === undefined || used.has(id)) return undefined;
      used.add(id);
      return id;
    };
    const first = values.map(({ at }, i) => find(moved, at, depths[i] ?? 0));
    return first.map((id, i) => id ?? find(stayed, values[i]?.at ?? 0, depths[i] ?? 0) ?? `v${this.next++}`);
  }

  private change(id: string, how: (text: string, at: number) => Changed, after: (ids: string[], at: number) => void): string | undefined {
    if (typeof this.source === 'string') return 'This is an older version.';
    if (this.stale) this.look();
    if (this.wrong) return this.wrong.how === 'broken' ? `Line ${this.wrong.broken.line} of the code cannot be read right now.` : 'This file is too large to change here.';
    const at = this.ids.indexOf(id);
    if (at < 0) return 'Somebody took this out.';
    const it = how(this.text, at);
    if (it.how === 'refused') return it.why;
    if (it.puts.length === 0) return undefined;
    const ids = [...this.ids];
    after(ids, at);
    this.known = ids;
    if (!this.source.put(it.puts)) {
      this.known = null;
      return 'Nobody can write here right now.';
    }
    this.look();
    return undefined;
  }

  /** Changes one value, or says why not. */
  set = (id: string, to: New): string | undefined => this.change(id, (text, at) => this.settings.set(text, this.format, at, to), () => {});
  add = (list: string, to: New): string | undefined => this.change(list, (text, at) => this.settings.add(text, this.format, at, to), (ids, at) => ids.splice(this.values[at]?.next ?? at + 1, 0, `v${this.next++}`));
  take = (id: string): string | undefined => this.change(id, (text, at) => this.settings.take(text, this.format, at), (ids, at) => ids.splice(at, 1));

  /** The line something is on, from 1, as the text is now. */
  lineOf(id: string): number {
    const at = this.places[1][this.ids.indexOf(id)] ?? 0;
    return this.text.slice(0, at).split('\n').length;
  }
}
