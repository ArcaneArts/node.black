// Looking at the screen of a computer: the connection, and putting pictures together
// from what comes over it. What is drawn on, and who draws, is not known here.

import type { ProgramHears, ProgramLine } from '@node-black/client';

export interface Monitor { name: string; width: number; height: number }
export interface Shape { w: number; h: number; x: number; y: number; png: string }
export type How = { from: { x: number; y: number } } | { fill: number } | { png: number } | { jpeg: number };
export interface Part { x: number; y: number; w: number; h: number; how: How }
/** A part with its bytes, if it has any. */
export interface Ready extends Part { bytes: Uint8Array | undefined }
export interface Picture { number: number; width: number; height: number; parts: readonly Ready[] }

export interface About {
  monitors: readonly Monitor[];
  monitor: number;
  control: boolean;
  clipboard: boolean;
  /** `linux`, `macos` or `windows`. */
  system: string;
  /** What is missing over there, such as something that macOS does not allow yet. */
  lacks?: string;
}

export type Tell =
  | { monitor: number } | { seen: number } | { move: { x: number; y: number } } | { button: { button: 'left' | 'middle' | 'right'; down: boolean } }
  | { wheel: { x: number; y: number } } | { key: { key: string; down: boolean } } | { text: string } | { copied: string } | { release: object } | { again: object };

export type Phase =
  | { at: 'opening' }
  | { at: 'open' }
  /** The connection is gone, since when. It is tried again. */
  | { at: 'lost'; since: number }
  | { at: 'over'; why: string };

export interface Shows {
  /** Draws a picture on what is there, and says when it is done. */
  draw(picture: Picture): Promise<void>;
  pointer(x: number, y: number): void;
  shape(shape: Shape | null): void;
  /** Somebody copied this on the computer. */
  copied(text: string): void;
}

const [SOON, LATER] = [400, 5_000];
/** What is said when a line went away and nobody decided anything, in `nbk-link`. */
const GONE: readonly string[] = ['the connection ended', 'nobody is there any more'];
/** The longest text that goes to the other clipboard, in bytes. */
export const LONGEST_COPY = 8 << 10;

export class Session {
  phase: Phase = { at: 'opening' };
  about: About | undefined;
  /** Its ID in the list of who uses the computer. */
  use = '';

  readonly #open: (ask: unknown, hears: ProgramHears) => ProgramLine;
  readonly #told = new Set<() => void>();
  #shows: Shows | undefined;
  #line: ProgramLine | undefined;
  #monitor = 0;
  /** A picture whose bytes are still coming. */
  #coming: { said: Omit<Picture, 'parts'> & { parts: readonly Part[] }; need: number; bytes: Uint8Array[]; got: number } | undefined;
  /** One after the other, or a later one could be drawn first. */
  #drawing: Promise<void> = Promise.resolve();
  #pause = SOON;
  #again: ReturnType<typeof setTimeout> | undefined;
  #turn = 0;

  constructor(open: (ask: unknown, hears: ProgramHears) => ProgramLine) {
    this.#open = open;
  }

  subscribe = (tell: () => void): (() => void) => {
    this.#told.add(tell);
    return () => this.#told.delete(tell);
  };
  now = (): Phase => this.phase;

  #set(phase: Phase) {
    this.phase = phase;
    for (const tell of this.#told) tell();
  }

  show(shows: Shows): void {
    this.#shows = shows;
    if (!this.#line && this.phase.at === 'opening') this.#connect();
  }

  #connect() {
    clearTimeout(this.#again);
    const turn = ++this.#turn;
    const mine = <A extends unknown[]>(does: (...all: A) => void) => (...all: A) => { if (turn === this.#turn) does(...all); };
    this.#coming = undefined;
    this.#line = this.#open({ monitor: this.#monitor }, {
      open: mine((ready, use) => { this.use = use; this.#pause = SOON; this.#hears(ready); this.#set({ at: 'open' }); }),
      bytes: mine((bytes) => this.#came(bytes)),
      note: mine((note) => this.#hears(note)),
      over: mine(({ problem, why }) => {
        this.#line = undefined;
        // Somebody decided it, here or there. Trying again would be rude.
        if (why !== undefined && !GONE.includes(why)) return this.#set({ at: 'over', why });
        if (problem && problem.wrong.error !== 'unavailable') return this.#set({ at: 'over', why: problem.message });
        if (this.phase.at !== 'lost') this.#set({ at: 'lost', since: Date.now() });
        this.#again = setTimeout(() => this.#connect(), this.#pause);
        this.#pause = Math.min(this.#pause * 2, LATER);
      }),
    });
  }

  #hears(note: unknown) {
    if (typeof note !== 'object' || note === null) return;
    const said = note as { open?: About; picture?: Omit<Picture, 'parts'> & { parts: readonly Part[] }; pointer?: { x: number; y: number }; shape?: Shape | null; copied?: string };
    if (said.open) {
      this.about = said.open;
      this.#monitor = said.open.monitor;
      for (const tell of this.#told) tell();
    } else if (said.picture) {
      const need = said.picture.parts.reduce((all, { how }) => all + ('png' in how ? how.png : 'jpeg' in how ? how.jpeg : 0), 0);
      this.#coming = { said: said.picture, need, bytes: [], got: 0 };
      this.#whole();
    } else if (said.pointer) this.#shows?.pointer(said.pointer.x, said.pointer.y);
    else if ('shape' in said) this.#shows?.shape(said.shape ?? null);
    else if (said.copied !== undefined) this.#shows?.copied(said.copied);
  }

  #came(bytes: Uint8Array) {
    if (!this.#coming) return;
    this.#coming.bytes.push(bytes);
    this.#coming.got += bytes.length;
    this.#whole();
  }

  /** Draws the picture once all of it is there. */
  #whole() {
    const it = this.#coming;
    if (!it || it.got < it.need) return;
    this.#coming = undefined;
    const all = new Uint8Array(it.got);
    let at = 0;
    for (const some of it.bytes) { all.set(some, at); at += some.length; }
    at = 0;
    const parts = it.said.parts.map((part): Ready => {
      const long = 'png' in part.how ? part.how.png : 'jpeg' in part.how ? part.how.jpeg : 0;
      at += long;
      return { ...part, bytes: long > 0 ? all.subarray(at - long, at) : undefined };
    });
    const [picture, turn] = [{ ...it.said, parts }, this.#turn];
    this.#drawing = this.#drawing.then(async () => {
      if (turn !== this.#turn) return;
      try {
        await this.#shows?.draw(picture);
        this.tell({ seen: picture.number });
      } catch {
        // Something of it cannot be drawn. The next one has all of it.
        this.tell({ seen: picture.number });
        this.tell({ again: {} });
      }
    });
  }

  tell(what: Tell): void {
    this.#line?.note(what);
  }

  choose(monitor: number): void {
    this.#monitor = monitor;
    if (this.about) this.about = { ...this.about, monitor };
    this.tell({ monitor });
    for (const tell of this.#told) tell();
  }

  /** Tries again after it was over. */
  again(): void {
    if (this.phase.at !== 'over') return;
    this.#set({ at: 'opening' });
    this.#connect();
  }

  wake(): void {
    if (this.phase.at !== 'lost') return;
    this.#pause = SOON;
    this.#connect();
  }

  leave(): void {
    this.#turn += 1;
    clearTimeout(this.#again);
    this.#line?.close();
    this.#line = undefined;
    this.#told.clear();
  }
}
