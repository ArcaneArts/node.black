// Messages on their way out. One is on screen from the moment it is sent until
// the channel itself has it, so it never flickers. If it was refused it stays,
// also when the app is closed, because somebody wrote it.

import { type Client, type Doing, type Moving, newId } from '@node-black/client';

export interface Letter {
  /** Made here, so sending it twice is the same as once. */
  id: string;
  text: string;
  at: number;
  thread?: string | undefined;
  answers?: string | undefined;
}
export interface Out extends Letter {
  /** Its number, once it went through. */
  n?: number | undefined;
  /** Why it was refused. */
  why?: string | undefined;
}
export type Shown = Out & { state: 'sending' | 'waiting' | 'failed' | 'sent' };

const NONE: readonly Out[] = [];
/** For the input of `send`: only what is there. */
const inputOf = ({ id, text, thread, answers }: Letter): Record<string, unknown> => ({ id, text, ...(thread && { thread }), ...(answers && { answers }) });
/** The message in a change that the client is sending, if it is one. */
function letterIn({ op, input, at }: Moving, ref: string): Letter | null {
  if (op !== 'call' || input.ref !== ref || input.action !== 'send') return null;
  const { id, text, thread, answers } = (input.input ?? {}) as Partial<Letter>;
  return id ? { id, text: text ?? '', at, thread, answers } : null;
}

export class Outbox {
  private readonly client: Client;
  private readonly all = new Map<string, readonly Out[]>();
  private readonly doing = new Map<string, Doing<'call'>>();
  private readonly tells = new Set<() => void>();

  constructor(client: Client) {
    this.client = client;
    for (const [ref, outs] of Object.entries(this.kept())) this.all.set(ref, outs);
  }

  subscribe = (tell: () => void): (() => void) => {
    this.tells.add(tell);
    return () => this.tells.delete(tell);
  };
  of = (ref: string): readonly Out[] => this.all.get(ref) ?? NONE;

  send(ref: string, text: string, more: Pick<Letter, 'thread' | 'answers'> = {}): string {
    const letter: Letter = { id: newId(), text, at: this.client.now(), ...more };
    this.go(ref, letter);
    return letter.id;
  }
  again(ref: string, id: string): void {
    const out = this.of(ref).find((one) => one.id === id);
    if (out) this.go(ref, { id: out.id, text: out.text, at: this.client.now(), thread: out.thread, answers: out.answers });
  }
  /** Takes back one that did not go through yet. */
  drop(ref: string, id: string): void {
    this.doing.get(id)?.undo();
    this.doing.delete(id);
    this.set(ref, this.of(ref).filter((one) => one.id !== id));
  }
  /** The channel has these now. */
  arrived(ref: string, has: (id: string) => boolean): void {
    const left = this.of(ref).filter((one) => !has(one.id));
    if (left.length < this.of(ref).length) this.set(ref, left);
  }
  /** Those that were waiting when the app was closed. The client still has them
   * and sends them by itself. */
  adopt(ref: string, moving: readonly Moving[]): void {
    const mine = this.of(ref);
    const more = moving.flatMap((one) => letterIn(one, ref) ?? []).filter((one) => !mine.some((had) => had.id === one.id));
    if (more.length > 0) this.set(ref, [...mine, ...more]);
  }

  private go(ref: string, letter: Letter): void {
    this.set(ref, [...this.of(ref).filter((one) => one.id !== letter.id), letter]);
    const it = this.client.do('call', { ref, action: 'send', on: null, input: inputOf(letter) }, { waits: true, quiet: true });
    this.doing.set(letter.id, it);
    const change = (to: Partial<Out>) => {
      this.doing.delete(letter.id);
      this.set(ref, this.of(ref).map((one) => (one.id === letter.id ? { ...one, ...to } : one)));
    };
    it.done.then(({ reply }) => change({ n: (reply as { n?: number } | null)?.n }), (e: unknown) => {
      // Taken back on purpose, so it is not here any more.
      if (this.doing.get(letter.id) === it) change({ why: e instanceof Error ? e.message : String(e) });
    });
  }
  private set(ref: string, outs: readonly Out[]): void {
    this.all.set(ref, outs);
    this.keep();
    for (const tell of this.tells) tell();
  }

  // Only what was refused. The client itself keeps what is still waiting.
  private get key(): string {
    return `chat.refused.${this.client.me}`;
  }
  private kept(): Record<string, Out[]> {
    try {
      return JSON.parse(localStorage.getItem(this.key) ?? '{}') as Record<string, Out[]>;
    } catch {
      return {};
    }
  }
  private keep(): void {
    try {
      const refused = [...this.all].map(([ref, outs]) => [ref, outs.filter((one) => one.why !== undefined)] as const).filter(([, outs]) => outs.length > 0);
      if (refused.length > 0) localStorage.setItem(this.key, JSON.stringify(Object.fromEntries(refused)));
      else localStorage.removeItem(this.key);
    } catch {
      // A private window. It stays until the app is closed.
    }
  }
}

/** What to draw after the messages the channel has, in the order it was sent. */
export function shown(outs: readonly Out[], ref: string, moving: readonly Moving[], thread: string | undefined, has: (id: string) => boolean): readonly Shown[] {
  const going = new Map(moving.flatMap((one) => {
    const letter = letterIn(one, ref);
    return letter ? [[letter.id, one.waiting] as const] : [];
  }));
  return outs
    .filter((one) => one.thread === thread && !has(one.id))
    .map((one): Shown => ({ ...one, state: one.why !== undefined ? 'failed' : going.has(one.id) ? (going.get(one.id) ? 'waiting' : 'sending') : 'sent' }))
    .toSorted((a, b) => (a.n ?? Number.MAX_SAFE_INTEGER) - (b.n ?? Number.MAX_SAFE_INTEGER) || a.at - b.at);
}

const boxes = new WeakMap<Client, Outbox>();
export function outboxOf(client: Client): Outbox {
  const had = boxes.get(client);
  if (had) return had;
  const box = new Outbox(client);
  boxes.set(client, box);
  return box;
}
