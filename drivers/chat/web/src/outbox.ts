// Messages on their way out. One is on screen from the moment it is sent until
// the channel itself has it, so it never flickers. If it was refused it stays,
// also when the app is closed, because somebody wrote it.

import { type Client, type Doing, type Moving, newId, refOf } from '@node-black/client';
import { type Attached, readAttached } from './model.ts';

export interface Letter {
  /** Made here, so sending it twice is the same as once. */
  id: string;
  text: string;
  at: number;
  thread?: string | undefined;
  answers?: string | undefined;
  /** Refs of files in the tree. */
  files?: readonly string[] | undefined;
  attached?: readonly Attached[] | undefined;
}
/** A file on its way, before the message can go. */
export interface Coming {
  name: string;
  bytes: number;
  /** For a picture: where this browser finds it already. */
  source?: string | undefined;
  width?: number | undefined;
  height?: number | undefined;
}
interface Bringing {
  files: readonly File[];
  /** The folder they go to, or null to keep them in the message alone. */
  into: string | null;
  /** Takes them back out of the folder. */
  undo: (() => void)[];
}
export interface Out extends Letter {
  coming?: readonly Coming[] | undefined;
  /** Its number, once it went through. */
  n?: number | undefined;
  /** Why it was refused. */
  why?: string | undefined;
}
export type Shown = Out & { state: 'sending' | 'waiting' | 'failed' | 'sent' };

const NONE: readonly Out[] = [];
/** For the input of `send`: only what is there. */
const inputOf = ({ id, text, thread, answers, files, attached }: Letter): Record<string, unknown> => ({
  id, text, ...(thread && { thread }), ...(answers && { answers }), ...(files?.length && { files }),
  ...(attached?.length && { blobs: attached.map((one) => one.blob), attached: attached.map(({ blob: _, ...about }) => about) }),
});
/** The message in a change that the client is sending, if it is one. */
function letterIn({ op, input, at }: Moving, ref: string): Letter | null {
  if (op !== 'call' || input.ref !== ref || input.action !== 'send') return null;
  const { id, text, thread, answers, files, blobs, attached } = (input.input ?? {}) as Partial<Letter> & { blobs?: unknown };
  return id ? { id, text: text ?? '', at, thread, answers, files, attached: readAttached(blobs, attached) } : null;
}

export class Outbox {
  private readonly client: Client;
  private readonly all = new Map<string, readonly Out[]>();
  private readonly doing = new Map<string, Doing<'call'>>();
  private readonly tells = new Set<() => void>();
  private readonly bringing = new Map<string, Bringing>();

  constructor(client: Client) {
    this.client = client;
    for (const [ref, outs] of Object.entries(this.kept())) this.all.set(ref, outs);
  }

  subscribe = (tell: () => void): (() => void) => {
    this.tells.add(tell);
    return () => this.tells.delete(tell);
  };
  of = (ref: string): readonly Out[] => this.all.get(ref) ?? NONE;
  isBringing = (id: string): boolean => this.bringing.has(id);

  /** `into` is the folder that the files go to. Null keeps them in the message. */
  send(ref: string, text: string, more: Pick<Letter, 'thread' | 'answers' | 'files' | 'attached'> = {}, files: readonly File[] = [], into: string | null = null): string {
    const letter: Letter = { id: newId(), text, at: this.client.now(), ...more };
    if (files.length > 0) void this.bring(ref, letter, { files, into, undo: [] });
    else this.go(ref, letter);
    return letter.id;
  }
  /** Puts it aside until its time. Whoever wrote it sees it waiting. */
  async later(ref: string, text: string, at: number, more: Pick<Letter, 'thread' | 'answers' | 'files' | 'attached'> = {}, files: readonly File[] = [], into: string | null = null): Promise<Doing<'call'>> {
    const letter: Letter = { id: newId(), text, at, ...more };
    const ready = files.length > 0 ? await this.up(letter, { files, into, undo: [] }, await Promise.all(files.map(shapeOf))) : letter;
    const { id: _, ...input } = inputOf(ready);
    return this.client.do('call', { ref, action: 'later', on: null, input: { ...input, at } }, { waits: true });
  }
  again(ref: string, id: string): void {
    const out = this.of(ref).find((one) => one.id === id);
    if (!out) return;
    const { id: same, text, thread, answers, files, attached } = out;
    const letter: Letter = { id: same, text, at: this.client.now(), thread, answers, files, attached };
    const had = this.bringing.get(id);
    if (had) void this.bring(ref, letter, had);
    else this.go(ref, letter);
  }
  /** Takes back one that did not go through yet. */
  drop(ref: string, id: string): void {
    this.doing.get(id)?.undo();
    this.doing.delete(id);
    for (const undo of this.bringing.get(id)?.undo ?? []) undo();
    this.bringing.delete(id);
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

  /** Files first, then the message. It is on screen all the while. */
  private async bring(ref: string, letter: Letter, it: Bringing): Promise<void> {
    const { files } = it;
    it.undo = [];
    this.bringing.set(letter.id, it);
    const shapes = await Promise.all(files.map(shapeOf));
    const coming = files.map(({ name, size }, i): Coming => ({ name, bytes: size, ...shapes[i] }));
    this.set(ref, [...this.of(ref).filter((one) => one.id !== letter.id), { ...letter, coming }]);
    const there = () => this.bringing.get(letter.id) === it;
    let ready: Letter;
    try {
      ready = await this.up(letter, it, shapes);
    } catch (e) {
      const why = e instanceof Error ? e.message : String(e);
      if (there()) this.set(ref, this.of(ref).map((one) => (one.id === letter.id ? { ...one, why } : one)));
      return;
    }
    // Taken back in the meantime.
    if (!there()) return;
    this.bringing.delete(letter.id);
    this.go(ref, ready, coming);
  }

  /** Brings the files where they belong, and gives the message that has them. */
  private async up(letter: Letter, it: Bringing, shapes: readonly Partial<Coming>[]): Promise<Letter> {
    const { client } = this;
    const { files, into } = it;
    if (into !== null) {
      const made = files.map((file) => {
        const id = newId();
        const doing = client.do('create', { in: into, name: file.name, rename: true, id }, { bytes: file, quiet: true });
        it.undo.push(doing.undo);
        return { ref: refOf(id), done: doing.done };
      });
      const all = Promise.all(made.map((one) => one.done));
      // Without a connection the client keeps all of it, in this order, also
      // when the app is closed.
      if (client.wire.online.get()) await all;
      else all.catch(() => {});
      return { ...letter, files: [...(letter.files ?? []), ...made.map((one) => one.ref)] };
    }
    await online(client);
    const attached = await Promise.all(files.map(async (file, i): Promise<Attached> => {
      const { id: blob } = await client.do('upload', { label: 'attachments' }, { bytes: file, quiet: true }).done;
      return { blob, name: file.name, bytes: file.size, width: shapes[i]?.width, height: shapes[i]?.height };
    }));
    return { ...letter, attached: [...(letter.attached ?? []), ...attached] };
  }

  private go(ref: string, letter: Letter, coming?: readonly Coming[]): void {
    this.set(ref, [...this.of(ref).filter((one) => one.id !== letter.id), { ...letter, coming }]);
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
      const lost = 'The app was closed before the files had arrived. Add them again.';
      const refused = [...this.all].map(([ref, outs]) => [ref, outs.flatMap(({ coming: _, ...one }) => (this.bringing.has(one.id) ? [{ ...one, why: lost }] : one.why !== undefined ? [one] : []))] as const).filter(([, outs]) => outs.length > 0);
      if (refused.length > 0) localStorage.setItem(this.key, JSON.stringify(Object.fromEntries(refused)));
      else localStorage.removeItem(this.key);
    } catch {
      // A private window. It stays until the app is closed.
    }
  }
}

/** What to draw after the messages the channel has, in the order it was sent. */
export function shown(outs: readonly Out[], ref: string, moving: readonly Moving[], thread: string | undefined, has: (id: string) => boolean, bringing: (id: string) => boolean = () => false, isOnline = true): readonly Shown[] {
  const going = new Map(moving.flatMap((one) => {
    const letter = letterIn(one, ref);
    return letter ? [[letter.id, one.waiting] as const] : [];
  }));
  return outs
    .filter((one) => one.thread === thread && !has(one.id))
    .map((one): Shown => ({ ...one, state: one.why !== undefined ? 'failed' : bringing(one.id) ? (isOnline ? 'sending' : 'waiting') : going.has(one.id) ? (going.get(one.id) ? 'waiting' : 'sending') : 'sent' }))
    .toSorted((a, b) => (a.n ?? Number.MAX_SAFE_INTEGER) - (b.n ?? Number.MAX_SAFE_INTEGER) || a.at - b.at);
}

const online = (client: Client): Promise<void> => new Promise((resolve) => {
  const { get, subscribe } = client.wire.online;
  if (get()) return resolve();
  const stop = subscribe(() => { if (get()) { stop(); resolve(); } });
});

/** How large a picture is, and where to show it from until it has arrived. */
async function shapeOf(file: File): Promise<Partial<Coming>> {
  if (!file.type.startsWith('image/') || typeof createImageBitmap !== 'function') return {};
  try {
    const picture = await createImageBitmap(file);
    const { width, height } = picture;
    picture.close();
    return { width, height, source: URL.createObjectURL(file) };
  } catch {
    // Not one that this browser can draw.
    return {};
  }
}

const boxes = new WeakMap<Client, Outbox>();
export function outboxOf(client: Client): Outbox {
  const had = boxes.get(client);
  if (had) return had;
  const box = new Outbox(client);
  boxes.set(client, box);
  return box;
}
