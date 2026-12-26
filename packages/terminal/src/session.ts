// One terminal, seen from here: opening it, and going back to it after the connection
// was gone. What is on the screen is not known here, only how much of it was printed.

import type { ProgramHears, ProgramLine } from '@node-black/client';

/** Where it is. */
export type Phase =
  | { at: 'opening' }
  | { at: 'open' }
  /** The connection is gone, since when. It is tried again. */
  | { at: 'lost'; since: number }
  /** The program in it ended. */
  | { at: 'over'; code: number | null; why: string | null }
  /** Another device has it. */
  | { at: 'taken' }
  /** Somebody or something ended it, or never let it begin. */
  | { at: 'ended'; why: string };

/** Whatever shows it. */
export interface Shows {
  /** Prints, and says once it is on the screen. */
  print(bytes: Uint8Array, done: () => void): void;
  /** Forgets everything, and prints what makes it look as if all of it was there. */
  clear(first: string): void;
  size(): { rows: number; cols: number };
}

export interface SessionOptions {
  /** Opens a stream to the computer. */
  open: (ask: unknown, hears: ProgramHears) => ProgramLine;
  /** One that is there already. Left out, a new one. */
  id?: string | undefined;
  now?: () => number;
}

/** After this many bytes on the screen the other side is told. */
const TELL = 8 << 10;
/** How long to wait before trying again, at first and at most. */
const [SOON, LATER] = [300, 5_000];
/** How often to look whether the other side is there, and how long it may take. */
const [BEAT, PATIENCE] = [5_000, 12_000];
/** The same after somebody came back to this window. */
const SURE = 3_000;

export class Session {
  /** What it is called, once it is open. */
  id: string | undefined;
  /** Its ID in the list of who uses the computer. */
  use = '';
  title = '';
  phase: Phase = { at: 'opening' };
  /** How long a key takes there and back, in milliseconds. */
  delay: number | undefined;

  readonly #options: SessionOptions;
  readonly #now: () => number;
  readonly #told = new Set<() => void>();
  #shows: Shows | undefined;
  #line: ProgramLine | undefined;
  /** How much of it came, is on the screen, and was told to the other side. */
  #at = 0;
  #seen = 0;
  #said = 0;
  /** Everything before this was on a screen before. What asks a question in there
   * was answered then. */
  #quiet = 0;
  #pause = SOON;
  #why: string | undefined;
  #again: ReturnType<typeof setTimeout> | undefined;
  #beat: ReturnType<typeof setInterval> | undefined;
  #asked = new Map<number, number>();
  #heard = 0;
  /** What somebody typed before it was open for the first time. */
  #early = '';
  /** Counts the connections, so that nothing late from an earlier one counts. */
  #turn = 0;

  constructor(options: SessionOptions) {
    this.#options = options;
    this.id = options.id;
    this.#now = options.now ?? (() => performance.now());
  }

  /** Hears when anything about it is different. */
  subscribe = (tell: () => void): (() => void) => {
    this.#told.add(tell);
    return () => this.#told.delete(tell);
  };
  /** The same object for as long as it is the same. */
  now = (): Phase => this.phase;

  #set(phase: Phase) {
    this.phase = phase;
    for (const tell of this.#told) tell();
  }

  /** Begins, once there is something to show it on. */
  show(shows: Shows): void {
    this.#shows = shows;
    if (!this.#line && this.phase.at === 'opening') this.#connect();
  }

  #connect() {
    clearTimeout(this.#again);
    const size = this.#shows?.size() ?? { rows: 24, cols: 80 };
    // With nothing on the screen yet, there is nothing to go on from.
    const ask = this.id === undefined ? { shell: { size } } : { again: { id: this.id, size, ...(this.#at > 0 && { have: this.#at }) } };
    const turn = ++this.#turn;
    const mine = <A extends unknown[]>(does: (...all: A) => void) => (...all: A) => { if (turn === this.#turn) does(...all); };
    this.#line = this.#options.open(ask, {
      open: mine((ready, use) => this.#opened(ready, use)),
      bytes: mine((bytes) => this.#came(bytes)),
      note: mine((note) => this.#hears(note)),
      over: mine((how) => this.#over(how)),
    });
  }

  #opened(ready: unknown, use: string) {
    const open = (ready as { open?: { id?: string; quiet?: number } }).open;
    this.id = open?.id ?? this.id;
    this.use = use;
    this.#quiet = open?.quiet ?? 0;
    this.#pause = SOON;
    this.#why = undefined;
    this.#asked.clear();
    this.#heard = this.#now();
    // What was printed here is on the screen by now, whatever got lost on the way.
    this.#said = this.#seen;
    clearInterval(this.#beat);
    this.#beat = setInterval(() => this.#look(PATIENCE), BEAT);
    this.#set({ at: 'open' });
    this.resize();
    if (this.#early) this.#line?.send(new TextEncoder().encode(this.#early));
    this.#early = '';
    this.#echo();
  }

  #came(bytes: Uint8Array) {
    this.#heard = this.#now();
    this.#at += bytes.length;
    const at = this.#at;
    this.#shows?.print(bytes, () => {
      // Something else was shown since.
      if (at > this.#at) return;
      this.#seen = Math.max(this.#seen, at);
      if (this.#seen === this.#at || this.#seen - this.#said >= TELL) this.#tell();
    });
  }

  #tell() {
    if (this.#seen === this.#said) return;
    this.#said = this.#seen;
    this.#line?.note({ seen: this.#seen });
  }

  #hears(note: unknown) {
    this.#heard = this.#now();
    if (typeof note !== 'object' || note === null) return;
    const said = note as { jump?: { from: number; first: string }; title?: string; echo?: number; taken?: object; over?: { code: number | null; why: string | null } };
    if (said.jump) {
      this.#at = this.#seen = this.#said = said.jump.from;
      this.#shows?.clear(said.jump.first);
    } else if (said.title !== undefined) {
      this.title = said.title;
      this.#set(this.phase);
    } else if (said.echo !== undefined) {
      const asked = this.#asked.get(said.echo);
      this.#asked.delete(said.echo);
      if (asked !== undefined) this.delay = this.#now() - asked;
      for (const tell of this.#told) tell();
    } else if (said.taken) this.#stop({ at: 'taken' });
    else if (said.over) {
      // Until we say so it is kept, for whoever has not heard it.
      this.#line?.note({ known: {} });
      this.#stop({ at: 'over', ...said.over });
    }
  }

  #over({ problem, why }: { problem?: { message: string; wrong: { error: string } }; why?: string }) {
    clearInterval(this.#beat);
    this.#line = undefined;
    // The computer or the server is not there. Everything else is an answer.
    if (problem && problem.wrong.error !== 'unavailable') return this.#stop({ at: 'ended', why: this.#why ?? problem.message });
    if (this.id === undefined && problem) return this.#stop({ at: 'ended', why: problem.message });
    // Somebody ended it, or the computer lost its own connection. Going back says
    // which of the two.
    this.#why ??= why;
    if (this.phase.at !== 'lost') this.#set({ at: 'lost', since: Date.now() });
    clearTimeout(this.#again);
    this.#again = setTimeout(() => this.#connect(), this.#pause);
    this.#pause = Math.min(this.#pause * 2, LATER);
  }

  #stop(phase: Phase) {
    this.#turn += 1;
    clearInterval(this.#beat);
    clearTimeout(this.#again);
    this.#line?.close();
    this.#line = undefined;
    this.#set(phase);
  }

  #echo() {
    const id = Math.floor(this.#now());
    this.#asked.set(id, this.#now());
    this.#line?.note({ echo: id });
  }

  /** Looks whether the other side is there. A phone can lose its connection without
   * anybody saying so. */
  #look(patience: number) {
    if (this.phase.at !== 'open') return;
    if (this.#now() - this.#heard > patience) return this.#broke();
    this.#echo();
  }

  #broke() {
    this.#turn += 1;
    this.#line?.close();
    this.#pause = SOON;
    this.#over({});
  }

  /** Somebody looks at this window again, or the network is back. */
  wake(): void {
    if (this.phase.at === 'lost') {
      this.#pause = SOON;
      this.#connect();
      return;
    }
    if (this.phase.at !== 'open') return;
    const since = this.#now();
    this.#echo();
    const turn = this.#turn;
    setTimeout(() => {
      if (turn === this.#turn && this.phase.at === 'open' && this.#heard <= since) this.#broke();
    }, SURE);
  }

  /** Whether what is printed right now was printed somewhere before. A terminal
   * answers questions in it, and nobody waits for that answer any more. */
  get replays(): boolean {
    return this.#seen < this.#quiet;
  }

  /** Sends what somebody typed. While nobody is there it is lost: it would arrive
   * much later, when nobody expects it. */
  type(text: string): boolean {
    // Whoever opens a new one begins to type at once.
    if (this.phase.at === 'opening' && this.id === undefined && this.#early.length < 4096) {
      this.#early += text;
      return true;
    }
    if (this.phase.at !== 'open' || this.replays) return false;
    this.#line?.send(new TextEncoder().encode(text));
    return true;
  }

  /** The screen has another size now. */
  resize(): void {
    const size = this.#shows?.size();
    if (size && this.phase.at === 'open') this.#line?.note({ size });
  }

  /** Takes it back from another device. */
  take(): void {
    if (this.phase.at !== 'taken') return;
    this.#set({ at: 'opening' });
    this.#connect();
  }

  /** Ends it, with everything it started. */
  end(): void {
    this.#line?.note({ end: {} });
  }

  /** Nobody looks from here any more. The terminal goes on. */
  leave(): void {
    this.#turn += 1;
    clearInterval(this.#beat);
    clearTimeout(this.#again);
    this.#line?.close();
    this.#line = undefined;
    this.#told.clear();
  }
}
