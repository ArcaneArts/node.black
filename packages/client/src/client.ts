// What a screen talks to. It keeps answers up to date while somebody looks at
// them, shows a change at once, and takes it back if the server says no.

import { elsewhere, holdsWork, LATER } from './elsewhere.ts';
import { type Answer, type Entry, type Event, type Input, type OpId, OPERATIONS, type Undone } from './generated.ts';
import { born, type Guess, guessFor, type Known, newEntry, withNew } from './guess.ts';
import type { Keep } from './keep.ts';
import { hasPath, nodeOf, pathOf, refOf } from './refs.ts';
import { isOut, Problem, Unreachable, type Wire } from './wire.ts';

/** What is known of an answer right now. */
export interface State<T> {
  data: T | undefined;
  /** Why there is no answer, or no newer one. */
  error: Error | undefined;
  /** Nothing to show yet, and it is on its way. */
  loading: boolean;
  /** It is from an earlier time, because the server cannot be reached. */
  old: boolean;
}

export interface Doing<O extends OpId> {
  /** What the server knows this change by. */
  request: string;
  /** The answer. There is no need to wait for it: if it goes wrong, the change
   * is taken back on screen and `onProblem` is told. */
  done: Promise<Answer<O>>;
  /** Takes it back, also while it waits for a connection. */
  undo: () => void;
}

export interface DoOptions<O extends OpId> {
  /** What answers will look like, for the action of a driver. For the operations
   * of the core this is known. */
  guess?: Guess | undefined;
  bytes?: Blob | undefined;
  /** Whether it may wait for a connection. For an action, take `can_wait` from
   * its definition. */
  waits?: boolean | undefined;
  /** The screen deals with a refusal itself, such as a form that shows it next
   * to a field. */
  quiet?: boolean | undefined;
  /** See `RunOptions`. */
  provesItself?: boolean | undefined;
  onDone?: ((answer: Answer<O>) => void) | undefined;
}

/** A change on its way. */
export interface Moving {
  request: string;
  op: OpId;
  input: Record<string, unknown>;
  at: number;
  /** Waiting for a connection. */
  waiting: boolean;
  /** From 0 to 1, for something with contents. */
  progress: number | undefined;
  bytes: number | undefined;
}

export interface ClientOptions {
  wire: Wire;
  /** The ID of whoever is signed in. */
  me: string;
  keep: Keep;
  /** A change was refused after the screen had shown it. */
  onProblem?: (problem: Error, change: { op: OpId; input: Record<string, unknown> }) => void;
  /** Something written without a connection could not go where it was meant to,
   * and was put here instead. */
  onElsewhere?: (made: Entry) => void;
  /** Nobody is signed in any more: they signed out, or were cut off. */
  onSignedOut?: () => void;
  /** Something was undone, perhaps not all of it. */
  onUndone?: (undone: Undone) => void;
  now?: () => number;
}

/** What may be made without a connection and sent later. Who has access is not
 * among them: a change that arrives hours late is worse than an error. */
const WAITS: ReadonlySet<OpId> = new Set<OpId>(['create', 'link', 'move', 'customize', 'trash', 'restore', 'write', 'merge', 'comment', 'set_comment', 'react', 'resolve', 'see_notices', 'set_choices']);
/** These look at everything, so any change may matter to them. */
const LOOSE: ReadonlySet<OpId> = new Set<OpId>(['find', 'search', 'suggest', 'backlinks', 'activity', 'changes', 'shared', 'list_trash', 'opened', 'opened_by', 'get_usage', 'avatars', 'connections', 'undo_since']);
/** Not worth keeping on the device, or wrong as soon as it is old. */
const FLEETING: ReadonlySet<OpId> = new Set<OpId>(['here', 'calls', 'search', 'suggest', 'opened', 'opened_by', 'changes', 'connections']);
/** What is about no node, and what it changes. */
const AFTER: Partial<Record<OpId, readonly OpId[]>> = { add_backup: ['get_backups'], remove_backup: ['get_backups'], backup_now: ['get_backups'], see_notices: ['me', 'notices'], set_quiet: ['get_notice_settings'], set_choices: ['get_choices'], set_defaults: ['get_choices'], silence: ['get_notice_settings'], set_avatar: ['me'], end_link: ['get_access'], make_link: ['get_access'], set_connection: ['get_access'] };
const FAST = 40;
const SLOW = 400;
const FRESH = 30_000;
const FORGET = 5 * 60_000;

type AnyInput = Record<string, unknown>;
interface Page {
  items: unknown[];
  next: string | null;
}
const isPage = (answer: unknown): answer is Page => typeof answer === 'object' && answer !== null && 'items' in answer && 'next' in answer;
const isEntry = (one: unknown): one is Entry => typeof one === 'object' && one !== null && 'holds_nodes' in one && 'ref' in one;
/** The node an answer is about, such as the one that was just made. */
const entryIn = (answer: unknown): Entry | undefined => (isEntry(answer) ? answer : typeof answer === 'object' && answer !== null && 'entry' in answer && isEntry(answer.entry) ? answer.entry : undefined);

export interface Place extends Pick<Keep, 'get' | 'set' | 'remove'> {
  keys(): Promise<string[]>;
}

/** One question that was asked, and what is known of the answer. */
class Held {
  readonly op: OpId;
  readonly input: AnyInput;
  readonly key: string;
  base: unknown = undefined;
  error: Error | undefined = undefined;
  old = false;
  stale = true;
  at = 0;
  /** How many items of a long list are wanted. */
  want = 1;
  users = 0;
  readonly tell = new Set<() => void>();
  fetching: Promise<void> | null = null;
  /** Goes up when an answer that is still on its way must not be used. */
  turn = 0;
  /** Nodes it shows, and nodes on the way to them. */
  shows: ReadonlySet<string> = new Set();
  above: ReadonlySet<string> = new Set();
  timer: ReturnType<typeof setTimeout> | undefined = undefined;
  seen: { base: unknown; error: unknown; old: boolean; loading: boolean; round: number; state: State<unknown> } | null = null;
  constructor(op: OpId, input: AnyInput) {
    this.op = op;
    this.input = input;
    this.key = keyOf(op, input);
  }
}

interface Pending {
  request: string;
  op: OpId;
  input: AnyInput;
  bytes: Blob | undefined;
  guess: Guess | undefined;
  waits: boolean;
  quiet: boolean;
  provesItself?: boolean | undefined;
  waiting: boolean;
  /** The server could not take it. It is tried again with the next
   * connection, and when the app starts. */
  stuck?: boolean;
  /** From an earlier time the app was open. */
  woken?: boolean;
  /** Something woken that this was written on top of, so it has that in it. */
  over?: Pending | undefined;
  at: number;
  progress: number | undefined;
  resolve: (answer: unknown) => void;
  reject: (e: Error) => void;
}

/** The same question always has the same key, however it was written. */
export function keyOf(op: OpId, input: AnyInput): string {
  const tidy = (value: unknown): unknown => {
    if (Array.isArray(value)) return value.map(tidy);
    if (typeof value !== 'object' || value === null) return value;
    return Object.fromEntries(Object.entries(value).filter(([, one]) => one !== undefined).sort(([a], [b]) => (a < b ? -1 : 1)).map(([name, one]) => [name, tidy(one)]));
  };
  return `${op} ${JSON.stringify(tidy(input))}`;
}

/** An ID nobody else has. `randomUUID` is missing on plain HTTP, which is how a
 * server at home is often reached. */
export const newId = (): string => [...crypto.getRandomValues(new Uint8Array(16))].map((byte) => byte.toString(16).padStart(2, '0')).join('');

export class Client {
  readonly me: string;
  readonly wire: Wire;
  readonly now: () => number;
  private readonly keep: Keep;
  private readonly options: ClientOptions;
  private readonly held = new Map<string, Held>();
  private pending: Pending[] = [];
  /** Goes up whenever a guess comes or goes. */
  private round = 0;
  private readonly entries = new Map<string, Entry>();
  private readonly paths = new Map<string, string>();
  /** Changes to the same thing go one after the other. */
  private readonly tails = new Map<string, Promise<unknown>>();
  private flushing = false;
  private last: number | undefined;
  /** When the latest change was made. No two have the same time, so that they
   * are sent in the order they were made, also after closing the app. */
  private latest = 0;
  private seen = 0;
  private readonly listeners = new Set<() => void>();
  private moving: readonly Moving[] = [];
  private readonly named = new Map<string, number>();
  private readonly hears = new Set<(event: Extract<Event, { type: 'live' }>) => void>();
  private stopNamed: (() => void) | undefined;
  private readonly known: Known;
  private awake = () => {};
  /** Once what was still waiting from last time is known again. */
  readonly woken = new Promise<void>((done) => { this.awake = done; });

  constructor(options: ClientOptions) {
    this.options = options;
    this.wire = options.wire;
    this.me = options.me;
    this.keep = options.keep;
    this.now = options.now ?? Date.now;
    this.known = {
      ref: (target) => (target.startsWith('node:') ? target : (this.paths.get(target) ?? target)),
      entry: (target) => this.entries.get(nodeOf(this.known.ref(target))),
      me: options.me,
      now: this.now,
    };
  }

  /** Begins to listen, and sends what is still waiting from last time. */
  start(): () => void {
    const stopWatching = this.wire.watch({ on: [], after: null }, (event) => this.happened(event));
    const stopOnline = this.wire.online.subscribe(() => {
      if (this.wire.online.get()) {
        for (const one of this.pending) one.stuck = false;
        void this.flush();
        for (const one of this.held.values()) if (one.old || one.error instanceof Unreachable) this.refresh(one, 0);
      }
      this.tellAll();
    });
    void this.wake();
    return () => {
      stopWatching();
      stopOnline();
      this.stopNamed?.();
    };
  }

  // Looking.

  /** One answer, kept up to date for as long as somebody subscribes to it. */
  subscribe<O extends OpId>(op: O, input: Input<O>, tell: () => void): () => void {
    const held = this.hold(op, input);
    held.users += 1;
    held.tell.add(tell);
    clearTimeout(held.timer);
    held.timer = undefined;
    if (held.stale || this.now() - held.at > FRESH) void this.fetch(held);
    return () => {
      held.users -= 1;
      held.tell.delete(tell);
      if (held.users > 0) return;
      clearTimeout(held.timer);
      held.timer = setTimeout(() => this.held.delete(held.key), FORGET);
      (held.timer as { unref?: () => void }).unref?.();
    };
  }

  /** What is known right now. The same object until something changes. */
  state<O extends OpId>(op: O, input: Input<O>): State<Answer<O>> {
    const held = this.hold(op, input);
    const { base, error, old } = held;
    const guessed = base === undefined && this.pending.some((one) => one.op === 'create' && this.bornFrom(one, held) !== undefined);
    const loading = base === undefined && error === undefined && !guessed;
    const { seen } = held;
    if (seen && seen.base === base && seen.error === error && seen.old === old && seen.loading === loading && seen.round === this.round) return seen.state as State<Answer<O>>;
    const data = this.guessed(held);
    // A guess about something else leaves this as it was.
    const state = seen && seen.state.data === data && seen.error === error && seen.old === old && seen.loading === loading ? seen.state : { data, error, loading, old };
    held.seen = { base, error, old, loading, round: this.round, state };
    return state as State<Answer<O>>;
  }

  /** Brings more of a long list. */
  more<O extends OpId>(op: O, input: Input<O>): void {
    const held = this.hold(op, input);
    if (!isPage(held.base) || held.base.next === null || held.fetching) return;
    held.want = held.base.items.length + 1;
    void this.fetch(held, true);
  }

  /** Something a screen knows better than the last answer, such as a text that was
   * just written there. Without it, the text would be older when it is opened
   * again without a connection. */
  know<O extends OpId>(op: O, input: Input<O>, answer: Answer<O>): void {
    const held = this.hold(op, input);
    held.base = answer;
    held.at = this.now();
    held.stale = true;
    // An answer that is on its way is from before.
    held.turn += 1;
    void this.keep.set(`answer:${held.key}`, { base: answer, at: held.at }).catch(() => {});
    this.notify(held);
  }

  /** Asks again for something that is on screen, when nothing changed that this
   * could hear of. */
  again<O extends OpId>(op: O, input: Input<O>): void {
    this.refresh(this.hold(op, input), 0);
  }

  /** Asks again for everything that is on screen, for somebody who wants to be
   * sure. Done once all of it was answered, or could not be. */
  async lookAgain(): Promise<void> {
    const all = [...this.held.values()].filter((one) => one.users > 0);
    for (const held of all) this.refresh(held, 0);
    await Promise.allSettled(all.map((one) => one.fetching));
  }

  /** The same for every answer of one kind, such as after something that only
   * changes that. */
  renew(op: OpId): void {
    for (const held of this.held.values()) if (held.op === op) this.refresh(held, FAST);
  }

  /** Asks once. Without a connection it answers with what this device has, and
   * with what was done on it since. */
  async ask<O extends OpId>(op: O, input: Input<O>): Promise<Answer<O>> {
    try {
      const answer = await this.wire.run(op, input);
      this.learn(input, answer);
      return answer;
    } catch (e) {
      if (!(e instanceof Unreachable)) throw e;
      const mine = new Held(op, input);
      mine.base = this.held.get(mine.key)?.base ?? (await this.kept(mine.key))?.base;
      const kept = this.guessed(mine);
      if (kept === undefined) throw e;
      return kept as Answer<O>;
    }
  }

  /** What is known about a node without asking, for a title while it loads. With
   * what is on its way, so that it never has the name from before a rename. */
  entry = (target: string): Entry | undefined => {
    const said = this.known.entry(target);
    if (!said) return undefined;
    return this.pending.reduce((now, one) => (one.guess ? (one.guess('get', { ref: said.ref } as Input<'get'>, now) as Entry) : now), said);
  };

  /** A place on this device for what a screen keeps by itself. It belongs to the
   * account, like everything that is kept here. */
  place(name: string): Place {
    const start = `${name}:`;
    return {
      get: (key) => this.keep.get(start + key),
      set: (key, value) => this.keep.set(start + key, value),
      remove: (key) => this.keep.remove(start + key),
      keys: async () => (await this.keep.all(start)).map(([key]) => key.slice(start.length)),
    };
  }

  /** Puts somebody's words into their own folder, because the page they belong to
   * does not take them any more, and says so. */
  async rescue(name: string, text: string): Promise<Entry> {
    const { entry } = await this.do('create', { in: `node:${this.me}`, name, rename: true } as Input<'create'>, { bytes: new Blob([text]), quiet: true }).done;
    this.options.onElsewhere?.(entry);
    return entry;
  }

  // Changing.

  /** Does something. It shows at once, and `undo` takes it back. */
  do<O extends OpId>(op: O, input: Input<O>, options: DoOptions<O> = {}): Doing<O> {
    const request = newId();
    const sent = input as AnyInput;
    let resolve: (answer: unknown) => void = () => {};
    let reject: (e: Error) => void = () => {};
    const done = new Promise<unknown>((yes, no) => {
      resolve = yes;
      reject = no;
    }) as Promise<Answer<O>>;
    // Whoever does not wait for it has been told in another way.
    done.catch(() => {});
    if (options.onDone) done.then(options.onDone, () => {});
    const pending: Pending = {
      request, op, input: sent, bytes: options.bytes, guess: options.guess ?? guessFor(op, input, this.known, request),
      waits: options.waits ?? WAITS.has(op), quiet: options.quiet ?? false, provesItself: options.provesItself, waiting: false, at: this.latest = Math.max(this.now(), this.latest + 1), progress: options.bytes ? 0 : undefined, resolve, reject,
    };
    if (op === 'write') pending.over = this.pending.find((one) => one.woken && one.op === 'write' && one.input.ref === sent.ref);
    // Whatever is done to it next can look it up already.
    const made = op === 'create' ? newEntry(input as Input<'create'>, this.known) : null;
    if (made) this.entries.set(nodeOf(made.ref), made);
    this.pending = [...this.pending, pending];
    this.changed();
    void this.send(pending);
    return { request, done, undo: () => this.undo(pending, done) };
  }

  private undo(pending: Pending, done: Promise<unknown>): void {
    if (pending.waiting) {
      // Nobody has heard of it yet.
      this.forget(pending);
      pending.reject(new Error('Undone before it was sent'));
      return;
    }
    done.then(() => {
      const input = { changes: [], requests: [pending.request] } as Input<'undo'>;
      this.do('undo', input, { onDone: (undone) => this.options.onUndone?.(undone) });
    }, () => {});
  }

  private async send(pending: Pending): Promise<void> {
    if (pending.waits && (!this.wire.online.get() || this.pending.some((one) => one.waiting && !one.stuck && one !== pending))) return this.wait(pending);
    const { ref, in: into, to, id } = pending.input;
    const before = [ref, into, to].flatMap((one) => this.tails.get(String(one)) ?? []);
    const run = Promise.all(before).then(async (): Promise<void> => {
      // The one before it may have begun to wait, and this must not overtake it.
      if (pending.waits && this.pending.some((one) => one.waiting && !one.stuck && one !== pending)) await this.wait(pending);
      else await this.attempt(pending);
    });
    // What is done to something new, or put in it, comes after it is made.
    const targets = [String(ref ?? into ?? pending.op), ...(pending.op === 'create' && id ? [`node:${id}`] : [])];
    for (const one of targets) this.tails.set(one, run);
    await run;
    for (const one of targets) if (this.tails.get(one) === run) this.tails.delete(one);
  }

  /** Of two choices the later one stays, and this one may have waited for days
   * while another device made one. How long ago it was holds up even if a clock is
   * wrong. */
  private toSend({ op, input, at, waiting, woken }: Pending): Input<OpId> {
    return (op === 'set_choices' && (waiting || woken) ? { ...input, ago: Math.max(0, this.now() - at) } : input) as Input<OpId>;
  }

  /** Sends it once. False if nobody answered. */
  private async attempt(pending: Pending): Promise<boolean> {
    try {
      const answer = await this.wire.run(pending.op, this.toSend(pending), {
        request: pending.request,
        bytes: pending.bytes,
        provesItself: pending.provesItself,
        onProgress: (sent, all) => {
          pending.progress = all > 0 ? sent / all : 1;
          this.told();
        },
      });
      this.arrived(pending, answer);
      return true;
    } catch (thrown) {
      const e = thrown instanceof Error ? thrown : new Error(String(thrown));
      const signedOut = isOut(e);
      // Being signed out is no answer to what was written. It is sent once the
      // same person is back.
      if ((e instanceof Unreachable || signedOut) && pending.waits) {
        if (!pending.waiting) await this.wait(pending, !signedOut);
        if (signedOut) this.options.onSignedOut?.();
        return false;
      }
      if (pending.waiting && e instanceof Problem) {
        if (await this.goElsewhere(pending, e)) return this.attempt(pending);
        if (LATER.has(e.wrong.error) && holdsWork(pending)) {
          pending.stuck = true;
          this.told();
          pending.reject(e);
          this.options.onProblem?.(e, { op: pending.op, input: pending.input });
          return true;
        }
      }
      this.forget(pending);
      pending.reject(e);
      if (signedOut) this.options.onSignedOut?.();
      if (!pending.quiet) this.options.onProblem?.(e, { op: pending.op, input: pending.input });
      return true;
    }
  }

  /** Puts something that waited where it can go. It keeps its place in the row,
   * because what waits behind it may be about it. */
  private async goElsewhere(pending: Pending, e: Problem): Promise<boolean> {
    const mine = `node:${this.me}`;
    if (!this.known.entry(mine)) await this.ask('get', { ref: mine } as Input<'get'>).catch(() => {});
    const input = elsewhere({ ...pending, woken: pending.woken ?? false }, e.wrong, this.known, newId);
    if (!input) return false;
    const { op, at, bytes, request: before, resolve, reject } = pending;
    const request = newId();
    // First kept, then forgotten, so that it is never in neither place.
    await this.keep.set(`change:${at}:${request}`, { op: 'create', input, bytes, at, request });
    await this.keep.remove(`change:${at}:${before}`);
    const told = (answer: unknown) => { const made = entryIn(answer); if (made) this.options.onElsewhere?.(made); };
    Object.assign(pending, { op: 'create', input, request, guess: guessFor('create', input, this.known, request) });
    if (op === 'create') pending.resolve = (answer) => { resolve(answer); told(answer); };
    else {
      // The page that wrote it hears that it was not saved there.
      reject(e);
      Object.assign(pending, { resolve: told, reject: () => {} });
    }
    this.changed();
    return true;
  }

  /** It went through. What was a guess is taken as true until the answers are
   * asked for again, so nothing flickers. */
  private arrived(pending: Pending, answer: unknown): void {
    const nodes = new Set<string>();
    this.collect(pending.input, nodes);
    this.collect(answer, nodes);
    const made = entryIn(answer);
    for (const held of this.held.values()) {
      let next = held.base === undefined ? this.bornFrom(pending, held) : pending.guess ? pending.guess(held.op, held.input as Input<OpId>, held.base as Answer<OpId>) : held.base;
      if (held.op === 'list' && made && isPage(next)) next = withNew(next, nodeOf(this.known.ref(String(held.input.ref))), made);
      // Undoing can touch anything, and the answer does not say what.
      const touched = next !== held.base || pending.op === 'undo' || AFTER[pending.op]?.includes(held.op) || this.matters(held, nodes, OPERATIONS[pending.op].does === 'changes');
      if (next !== held.base) held.base = next;
      if (touched) {
        // An answer that is on its way may be from before.
        held.turn += 1;
        this.refresh(held, FAST);
      }
    }
    this.learn(pending.input, answer);
    // Written later on the same page, so it has that in it.
    if (pending.op === 'write') for (const one of this.pending) if (one !== pending && one.stuck && one.op === 'write' && one.input.ref === pending.input.ref) this.forget(one);
    this.forget(pending);
    pending.resolve(answer);
  }

  private drop(pending: Pending): void {
    this.pending = this.pending.filter((one) => one !== pending);
    this.changed();
  }

  /** The same, and it is not kept on this device either. */
  private forget(pending: Pending): void {
    void this.keep.remove(`change:${pending.at}:${pending.request}`).catch(() => {});
    this.drop(pending);
  }

  /** Keeps a change on this device until there is a connection. */
  private async wait(pending: Pending, send = true): Promise<void> {
    pending.waiting = true;
    pending.progress = undefined;
    const older = pending.over && this.pending.includes(pending.over) ? pending.over : undefined;
    if (older) pending.input = { ...pending.input, base: older.input.base };
    this.told();
    const { op, input, bytes, at, request } = pending;
    try {
      // What it is about, for a name if it has to go somewhere else.
      const about = typeof input.ref === 'string' ? this.known.entry(input.ref) : undefined;
      await this.keep.set(`change:${at}:${request}`, { op, input, bytes, at, request, about });
    } catch (e) {
      // If it cannot be kept it must not look as if it was.
      this.drop(pending);
      const error = e instanceof Error ? e : new Error(String(e));
      pending.reject(error);
      this.options.onProblem?.(error, { op, input });
      return;
    }
    if (older) this.forget(older);
    if (send && this.wire.online.get()) void this.flush();
  }

  /** Sends what waited, in the order it was made. */
  private async flush(): Promise<void> {
    if (this.flushing) return;
    this.flushing = true;
    try {
      const first = () => this.pending.find((one) => one.waiting && !one.stuck);
      for (let next = first(); next && this.wire.online.get(); next = first()) {
        if (!(await this.attempt(next))) break;
      }
    } finally {
      this.flushing = false;
    }
  }

  /** Changes that were still waiting when the app was closed. */
  private async wake(): Promise<void> {
    const seen = await this.keep.get('seen').catch(() => undefined);
    if (typeof seen === 'number' && seen > this.seen) {
      this.seen = seen;
      this.told();
    }
    const kept = await this.keep.all('change:').catch(() => []);
    const woken = kept.flatMap(([, value]): Pending[] => {
      const { op, input, bytes, at, request, about } = value as Pick<Pending, 'op' | 'input' | 'bytes' | 'at' | 'request'> & { about?: Entry };
      if (about && !this.known.entry(about.ref)) this.entries.set(nodeOf(about.ref), about);
      if (this.pending.some((one) => one.request === request)) return [];
      this.latest = Math.max(this.latest, at);
      return [{ op, input, bytes, at, request, guess: guessFor(op, input as Input<OpId>, this.known, request), waits: true, quiet: false, waiting: true, woken: true, progress: undefined, resolve: () => {}, reject: () => {} }];
    });
    if (woken.length > 0) {
      this.pending = [...woken, ...this.pending];
      this.changed();
    }
    this.awake();
    if (this.wire.online.get()) await this.flush();
  }

  // Hearing.

  private happened(event: Event): void {
    this.heard();
    switch (event.type) {
      case 'changed': {
        if (event.it.change !== null) {
          if (this.last !== undefined && event.it.change <= this.last) return;
          this.last = event.it.change;
        }
        const node = nodeOf(event.it.ref);
        const nodes = new Set([node]);
        if (event.parent) nodes.add(event.parent);
        // It may be empty now, which is drawn in the folder that it is in.
        if (event.from) nodes.add(event.from);
        // Every folder on the way says when something in it last changed.
        for (const one of this.entries.get(node)?.above ?? this.entries.get(event.parent ?? '')?.above ?? []) nodes.add(nodeOf(one.ref));
        const { what } = event.it;
        const moves = what !== 'contents' && what !== 'records' && what !== 'look' && what !== 'nothing';
        for (const held of this.held.values()) if (this.matters(held, nodes, true, moves ? node : undefined)) this.refresh(held, LOOSE.has(held.op) ? SLOW : FAST);
        return;
      }
      case 'here': {
        const held = this.hold('here', { ref: event.ref });
        held.base = event.who;
        held.stale = false;
        this.notify(held);
        return;
      }
      case 'live':
        for (const hear of this.hears) hear(event);
        return;
      case 'call': {
        const held = this.hold('calls', {});
        // An answer on its way is older than this.
        held.turn += 1;
        if (held.base === undefined) return this.refresh(held, FAST);
        const { call } = event;
        const rest = (held.base as Answer<'calls'>).filter((one) => one.ref !== event.ref);
        held.base = call ? [...rest, call] : rest;
        this.notify(held);
        return;
      }
      case 'program':
        for (const held of this.held.values()) if (held.op === 'programs' || held.op === 'uses') this.refresh(held, FAST);
        return;
      case 'job':
        for (const held of this.held.values()) if (held.op === 'jobs' || (held.op === 'get_job' && (held.input as { id: string }).id === event.id)) this.refresh(held, FAST);
        return;
      case 'notice':
        for (const held of this.held.values()) if (held.op === 'notices' || held.op === 'me') this.refresh(held, FAST);
        return;
      case 'people':
        for (const held of this.held.values()) if (held.op === 'avatars' || held.op === 'me') this.refresh(held, FAST);
        return;
      case 'choices':
        for (const held of this.held.values()) if (held.op === 'get_choices') this.refresh(held, FAST);
        return;
      // It is about everything in there, and happens once in a while.
      case 'away':
      case 'access':
      case 'behind':
        for (const held of this.held.values()) this.refresh(held, FAST);
        return;
      default: {
        const never: never = event;
        return never;
      }
    }
  }

  /** Hears messages that are not kept, such as that somebody is typing, and
   * who is at a node. */
  listen(node: string, hear?: (event: Extract<Event, { type: 'live' }>) => void): () => void {
    const ref = refOf(nodeOf(this.known.ref(node)));
    const heard = hear && ((event: Extract<Event, { type: 'live' }>) => event.ref === ref && hear(event));
    if (heard) this.hears.add(heard);
    this.named.set(ref, (this.named.get(ref) ?? 0) + 1);
    if (this.named.get(ref) === 1) this.watchNamed();
    return () => {
      if (heard) this.hears.delete(heard);
      const left = (this.named.get(ref) ?? 1) - 1;
      if (left > 0) this.named.set(ref, left);
      else {
        this.named.delete(ref);
        this.watchNamed();
      }
    };
  }

  private watchNamed(): void {
    this.stopNamed?.();
    this.stopNamed = undefined;
    const on = [...this.named.keys()];
    // The first watch already tells about changes.
    if (on.length > 0) this.stopNamed = this.wire.watch({ on, after: null }, (event) => (event.type === 'here' || event.type === 'live') && this.happened(event));
  }

  // How things are going.

  /** Tells whenever the connection, or what is on its way, changes. */
  onStatus = (tell: () => void): (() => void) => {
    this.listeners.add(tell);
    return () => this.listeners.delete(tell);
  };
  /** Changes that did not arrive yet, oldest first. */
  onTheWay = (): readonly Moving[] => this.moving;
  /** When the server last said anything. */
  lastSeen = (): number => this.seen;

  // Inside.

  private hold(op: OpId, input: AnyInput): Held {
    const { after: _, ...rest } = input;
    const key = keyOf(op, rest);
    let held = this.held.get(key);
    if (!held) {
      held = new Held(op, rest);
      this.held.set(key, held);
    }
    return held;
  }

  private guessed(held: Held): unknown {
    let answer: unknown = held.base;
    for (const one of this.pending) {
      // About something that only this device knows so far.
      if (answer === undefined) answer = this.bornFrom(one, held);
      else if (one.guess) answer = one.guess(held.op, held.input as Input<OpId>, answer as Answer<OpId>);
    }
    return answer;
  }

  private bornFrom(one: Pending, held: Held): unknown {
    return one.op === 'create' && !one.bytes ? born(one.input as Input<'create'>, held.op, held.input as Input<OpId>, this.known) : undefined;
  }

  private fetch(held: Held, onlyMore = false): Promise<void> {
    if (held.fetching) return held.fetching;
    let more = onlyMore;
    const run = async () => {
      if (held.base === undefined && !FLEETING.has(held.op)) {
        const kept = await this.kept(held.key);
        if (kept && held.base === undefined) {
          held.base = kept.base;
          held.at = kept.at;
          this.mark(held);
          this.notify(held);
        }
      }
      for (;;) {
        const turn = held.turn;
        held.stale = false;
        try {
          const answer = await this.load(held, more);
          if (held.turn !== turn) {
            // Something changed meanwhile, so all of it is asked for again.
            more = false;
            continue;
          }
          held.base = answer;
          held.error = undefined;
          held.old = false;
          held.at = this.now();
          this.learn(held.input, answer);
          this.mark(held);
          if (!FLEETING.has(held.op)) void this.keep.set(`answer:${held.key}`, { base: answer, at: held.at }).catch(() => {});
        } catch (thrown) {
          const e = thrown instanceof Error ? thrown : new Error(String(thrown));
          held.error = e;
          held.old = held.base !== undefined;
          held.stale = true;
          // It is not theirs to see any more, or it is gone.
          if (isOut(e)) this.options.onSignedOut?.();
          if (isOut(e) || (e instanceof Problem && ['not_found', 'no_access'].includes(e.wrong.error))) {
            held.base = undefined;
            held.old = false;
            void this.keep.remove(`answer:${held.key}`).catch(() => {});
          }
        }
        return;
      }
    };
    held.fetching = run().finally(() => {
      held.fetching = null;
      this.notify(held);
    });
    return held.fetching;
  }

  /** Asks the server. A long list is asked for in parts, as far as it was
   * shown before. */
  private async load(held: Held, onlyMore: boolean): Promise<unknown> {
    const had = held.base;
    let all: Page | undefined = onlyMore && isPage(had) ? had : undefined;
    let after = all?.next ?? undefined;
    for (;;) {
      const answer: unknown = await this.wire.run(held.op, { ...held.input, ...(after !== undefined && { after }) } as Input<OpId>);
      this.heard();
      if (!isPage(answer)) return answer;
      // What else it says, such as whether there may be more soon, is newest at the end.
      all = { ...answer, items: all ? [...all.items, ...answer.items] : answer.items };
      if (answer.next === null || all.items.length >= held.want) {
        held.want = Math.max(held.want, all.items.length);
        return all;
      }
      after = answer.next;
    }
  }

  private refresh(held: Held, wait: number): void {
    held.stale = true;
    // Nobody looks at it. It is asked for again when somebody does.
    if (held.users === 0 || held.timer !== undefined) return;
    const go = () => {
      held.timer = undefined;
      if (held.fetching) {
        held.turn += 1;
        return;
      }
      void this.fetch(held);
    };
    if (wait === 0) go();
    else held.timer = setTimeout(go, wait);
  }

  private async kept(key: string): Promise<{ base: unknown; at: number } | undefined> {
    return (await this.keep.get(`answer:${key}`).catch(() => undefined)) as { base: unknown; at: number } | undefined;
  }

  /** Remembers what an answer says about nodes. */
  private learn(input: unknown, answer: unknown): void {
    const add = (entry: Entry) => {
      if (entry.ref.includes('#') || entry.ref.slice(5).includes('/')) return;
      this.entries.set(nodeOf(entry.ref), entry);
    };
    if (isEntry(answer)) {
      add(answer);
      const { ref } = input as { ref?: unknown };
      if (typeof ref === 'string' && ref.startsWith('/')) this.paths.set(ref, answer.ref);
      if (hasPath(answer)) this.paths.set(pathOf(answer), answer.ref);
    } else if (isPage(answer)) {
      const few = answer.items.length <= 500;
      for (const one of answer.items) {
        if (!isEntry(one)) continue;
        add(one);
        if (few && hasPath(one)) this.paths.set(pathOf(one), one.ref);
      }
    } else {
      const one = entryIn(answer);
      if (one) add(one);
    }
  }

  /** Every node that a value mentions. */
  private collect(value: unknown, into: Set<string>, above?: Set<string>): void {
    if (typeof value === 'string') {
      if (value.startsWith('node:')) into.add(nodeOf(value));
      else if (value.startsWith('/')) {
        const ref = this.paths.get(value);
        if (ref) into.add(nodeOf(ref));
      }
    } else if (Array.isArray(value)) for (const one of value) this.collect(one, into, above);
    else if (typeof value === 'object' && value !== null) {
      for (const [name, one] of Object.entries(value)) this.collect(one, name === 'above' ? (above ?? new Set()) : into, above);
    }
  }

  private mark(held: Held): void {
    const shows = new Set<string>();
    const above = new Set<string>();
    this.collect(held.input, shows, above);
    this.collect(held.base, shows, above);
    held.shows = shows;
    held.above = above;
  }

  /** Whether a change to some nodes can matter to an answer. */
  private matters(held: Held, nodes: ReadonlySet<string>, any: boolean, moved?: string): boolean {
    if (held.op === 'kinds' || held.op === 'here') return false;
    if (LOOSE.has(held.op)) return any;
    if (moved !== undefined && held.above.has(moved)) return true;
    // Nothing was found there, so it could be anything that comes.
    if (held.base === undefined) return any;
    for (const one of nodes) if (held.shows.has(one)) return true;
    return false;
  }

  private notify(held: Held): void {
    for (const tell of held.tell) tell();
  }

  /** A guess came or went. */
  private changed(): void {
    this.round += 1;
    for (const held of this.held.values()) this.notify(held);
    this.told();
  }

  private told(): void {
    this.moving = this.pending.map(({ request, op, input, at, waiting, progress, bytes }) => ({ request, op, input, at, waiting, progress, bytes: bytes?.size }));
    for (const tell of this.listeners) tell();
  }

  private tellAll(): void {
    for (const held of this.held.values()) this.notify(held);
    this.told();
  }

  private heard(): void {
    const now = this.now();
    if (now - this.seen > 10_000) void this.keep.set('seen', now).catch(() => {});
    this.seen = now;
  }
}
