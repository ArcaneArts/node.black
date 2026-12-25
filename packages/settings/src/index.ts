/// <reference path="./address.d.ts" />
// Reads files with settings, and changes one value without touching the rest.
// All of it happens in `crates/nbk-settings`, which the server uses as well, so
// there is one opinion about what is safe. This is only the way there.

/** In the order of `format_of` in `wasm/src/lib.rs`. */
const FORMATS = ['json', 'json5', 'yaml', 'toml', 'properties', 'ini', 'xml'] as const;
/** In the order of `number_of` there. */
const WHAT = ['group', 'list', 'text', 'number', 'bool', 'nothing', 'date', 'code'] as const;
const KINDS = ['text', 'written', 'bool', 'nothing', 'typed'] as const;

export type Format = (typeof FORMATS)[number];
export type What = (typeof WHAT)[number];

/** One value, or a group or a list with others. Places are letters of the text. */
export interface Value {
  /** The one it is in, by its number. The first one is the whole file. */
  parent: number;
  /** Its name, or its place in a list. */
  key: string | number;
  /** Which one with this name it is, from 1. 0 if there is only one. */
  nth: number;
  what: What;
  /** Where its name begins. */
  at: number;
  from: number;
  to: number;
  text: string;
  /** The first value that is not in it. */
  next: number;
  /** Other places in the file repeat it. */
  shared: boolean;
  /** A list that can grow and shrink. */
  simple: boolean;
  /** Why only the code can change it, for people. */
  locked: string;
}

/** What a value becomes. `written` is spelled exactly like that, such as `1.20`.
 * `typed` is for where nobody knows what it should be: what reads as a number is
 * one, and everything else is a text. */
export type New = { kind: 'text' | 'written' | 'typed'; text: string } | { kind: 'bool'; on: boolean } | { kind: 'nothing' };

/** Letters to put in the place of others. */
export interface Put {
  from: number;
  to: number;
  insert: string;
}

export interface Broken {
  at: number;
  /** From 1. */
  line: number;
  why: string;
}

export type Found = { how: 'read'; values: readonly Value[] } | { how: 'broken'; broken: Broken } | { how: 'large'; many: number };
export type Changed = { how: 'fine'; puts: readonly Put[] } | { how: 'refused'; why: string };

type Row = [number, string | number, number, number, number, number, number, string, number, number, string];
type Answer = { values: Row[] } | { broken: Broken } | { many: number } | { puts: [number, number, string][] } | { refused: string };

interface Exports {
  memory: WebAssembly.Memory;
  room: (which: number, bytes: number) => number;
  answer: () => number;
  read: (format: number, bytes: number) => number;
  change: (format: number, bytes: number, does: number, value: number, kind: number, bytesOfNew: number) => number;
}

export class Settings {
  private readonly wasm: Exports;

  private constructor(wasm: Exports) {
    this.wasm = wasm;
  }

  static async of(bytes: BufferSource): Promise<Settings> {
    const { instance } = await WebAssembly.instantiate(bytes, {});
    return new Settings(instance.exports as unknown as Exports);
  }

  private put(which: 0 | 1, text: string): number {
    const most = text.length * 3;
    const at = this.wasm.room(which, most);
    return new TextEncoder().encodeInto(text, new Uint8Array(this.wasm.memory.buffer, at, most)).written;
  }

  private answer(bytes: number): Answer {
    return JSON.parse(new TextDecoder().decode(new Uint8Array(this.wasm.memory.buffer, this.wasm.answer(), bytes))) as Answer;
  }

  read(text: string, format: Format): Found {
    const said = this.answer(this.wasm.read(FORMATS.indexOf(format), this.put(0, text)));
    if ('broken' in said) return { how: 'broken', broken: said.broken };
    if ('values' in said) return { how: 'read', values: said.values.map(valueOf) };
    return { how: 'large', many: 'many' in said ? said.many : 0 };
  }

  private change(text: string, format: Format, does: 0 | 1 | 2, value: number, it: New): Changed {
    const words = it.kind === 'bool' ? String(it.on) : it.kind === 'nothing' ? '' : it.text;
    const said = this.answer(this.wasm.change(FORMATS.indexOf(format), this.put(0, text), does, value, KINDS.indexOf(it.kind), this.put(1, words)));
    if ('puts' in said) return { how: 'fine', puts: said.puts.map(([from, to, insert]) => ({ from, to, insert })) };
    return { how: 'refused', why: 'refused' in said ? said.refused : 'broken' in said ? `Line ${said.broken.line} cannot be read.` : 'This cannot be changed here.' };
  }

  /** What to put where so that a value says something else. */
  set = (text: string, format: Format, value: number, it: New): Changed => this.change(text, format, 0, value, it);
  /** The same for one more at the end of a list. */
  add = (text: string, format: Format, list: number, it: New): Changed => this.change(text, format, 1, list, it);
  /** The same for one less in a list. */
  take = (text: string, format: Format, value: number): Changed => this.change(text, format, 2, value, { kind: 'nothing' });
}

const valueOf = ([parent, key, nth, what, at, from, to, text, next, flags, locked]: Row): Value => ({ parent, key, nth, what: WHAT[what] ?? 'code', at, from, to, text, next, shared: (flags & 1) !== 0, simple: (flags & 2) !== 0, locked });

/** Which format a file is in, by its name. */
export function formatOf(name: string): Format | undefined {
  const dot = name.lastIndexOf('.');
  const ending = dot > 0 ? name.slice(dot + 1).toLowerCase() : '';
  return ending === 'yml' ? 'yaml' : ending === 'jsonc' ? 'json' : FORMATS.find((one) => one === ending);
}

let loading: Promise<Settings> | undefined;

/** Loads it, once for the whole page. */
export function loadSettings(): Promise<Settings> {
  loading ??= import('virtual:nbk-settings').then(({ default: address }) => fetch(address)).then((got) => {
    if (!got.ok) throw new Error(`the settings reader could not be loaded: ${got.status}`);
    return got.arrayBuffer();
  }).then((bytes) => Settings.of(bytes));
  // Without a connection it may be there the next time.
  loading.catch(() => { loading = undefined; });
  return loading;
}
