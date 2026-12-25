// The rows that are in sight. A table can have a hundred thousand of them, so
// only the ones on the screen are asked for, and a few around them.
//
// Rows are kept by ID. When somebody adds one at the top, every other row moves
// on by one, and not a single one has to be asked for again.

import type { Client, Input } from '@node-black/client';
import type { Looked, Row } from './model.ts';

/** How many are asked for together. */
const TOGETHER = 60;
/** Parts that stay after they went out of sight, for scrolling back. */
const STAY = 24;

interface Part {
  ids: readonly string[];
  /** Hears about changes for as long as it is kept. */
  stop: () => void;
  read: () => void;
}

export class RowStore {
  private readonly rows = new Map<string, Row>();
  /** What rows are called that a relation leads to. */
  readonly titles = new Map<string, string | null>();
  private readonly parts = new Map<string, Part>();
  private readonly partOf = new Map<string, string>();
  private readonly tell = new Set<() => void>();
  private version = 0;
  private told = false;
  private next = 0;

  private readonly client: Client;
  private readonly ref: string;
  private readonly look: Readonly<Record<string, unknown>>;

  /** @param look What every question about these rows says, such as the view. */
  constructor(client: Client, ref: string, look: Readonly<Record<string, unknown>>) {
    [this.client, this.ref, this.look] = [client, ref, look];
  }

  subscribe = (tell: () => void): (() => void) => {
    this.tell.add(tell);
    return () => { this.tell.delete(tell); };
  };
  /** Another number after every change. */
  now = (): number => this.version;
  row = (id: string): Row | undefined => this.rows.get(id);

  /** Takes in rows that are known from somewhere else: the first page, or a new
   * one that the server has not heard of. */
  learn({ rows = [], titles = {} }: Looked): void {
    let news = false;
    for (const row of rows) {
      if (this.rows.get(row.id) === row) continue;
      this.rows.set(row.id, row);
      news = true;
    }
    for (const [ref, title] of Object.entries(titles)) this.titles.set(ref, title);
    if (news) this.changed();
  }

  /** Says which rows are in sight. The ones nobody asked for yet are asked for. */
  see(ids: readonly string[]): void {
    const missing = ids.filter((id) => !this.partOf.has(id));
    for (let at = 0; at < missing.length; at += TOGETHER) this.ask(missing.slice(at, at + TOGETHER));
    // The parts in sight become the newest, and the oldest go.
    for (const key of new Set(ids.map((id) => this.partOf.get(id)))) {
      const part = key === undefined ? undefined : this.parts.get(key);
      if (!part || key === undefined) continue;
      this.parts.delete(key);
      this.parts.set(key, part);
    }
    for (const [key, part] of this.parts) {
      if (this.parts.size <= STAY) break;
      this.drop(key, part);
    }
  }

  stop(): void {
    for (const [key, part] of this.parts) this.drop(key, part);
  }

  private drop(key: string, part: Part): void {
    part.stop();
    this.parts.delete(key);
    for (const id of part.ids) if (this.partOf.get(id) === key) this.partOf.delete(id);
  }

  private ask(ids: readonly string[]): void {
    const key = String((this.next += 1));
    const input: Input<'call'> = { ref: this.ref as Input<'call'>['ref'], action: 'look', input: { ...this.look, rows: ids } };
    let last: unknown;
    const read = () => {
      const { data } = this.client.state('call', input);
      if (!data || data.reply === last) return;
      last = data.reply;
      this.learn(data.reply as Looked);
    };
    for (const id of ids) this.partOf.set(id, key);
    this.parts.set(key, { ids, read, stop: this.client.subscribe('call', input, read) });
    // It may be known from last time.
    read();
  }

  private changed(): void {
    this.version += 1;
    if (this.told) return;
    this.told = true;
    // Several parts often arrive together. The screen is drawn once.
    queueMicrotask(() => {
      this.told = false;
      for (const tell of this.tell) tell();
    });
  }
}
