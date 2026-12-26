// The real thing behind `Wire`, for a browser: every operation over HTTP.

import { type Answer, type Event, type Input, OPERATIONS, type OpId, type Wrong } from './generated.ts';
import { OPEN, openLine, type Socket } from './line.ts';
import { Problem, type RunOptions, Unreachable, type Wire } from './wire.ts';

export interface HttpOptions {
  /** Where the server is. Left out, where the page came from. */
  base?: string | undefined;
  /** Somebody to act as, for an Admin of everything. */
  actAs?: string | undefined;
  /** How to ask. For tests, which have no browser to keep a cookie. */
  fetch?: typeof fetch | undefined;
  /** How to open a lasting connection. For tests as well. */
  socket?: ((address: string) => Socket) | undefined;
  /** Sends every file in one piece. What somebody sends with a link is short, and
   * the server takes no parts from them. */
  whole?: boolean | undefined;
  /** How often to look for changes where there can be no lasting connection, in
   * milliseconds. */
  every?: number | undefined;
}

/** Contents above this size are sent in parts, and go on after a break. */
const LARGE = 4 << 20;
/** How large a part gets at most. */
const PART = 64 << 20;
/** How long a part should take, so that a break costs little. */
const PACE = 2_000;
/** How long an upload keeps trying without getting anywhere. */
const PATIENCE = 120_000;
/** How long to wait before asking whether the server is back, at first and at
 * most. */
const [SOON, SELDOM] = [500, 10_000];

const wait = (ms: number, signal?: AbortSignal) =>
  new Promise<void>((resolve, reject) => {
    const stop = () => (clearTimeout(timer), reject(signal?.reason));
    const timer = setTimeout(() => (signal?.removeEventListener('abort', stop), resolve()), ms);
    if (signal?.aborted) stop();
    else signal?.addEventListener('abort', stop, { once: true });
  });

/** An address with the input of an operation in it. Several of something repeat
 * the name, and anything with parts is JSON. */
export function query(input: object): string {
  const out = new URLSearchParams();
  const text = (value: unknown) => (typeof value === 'object' ? JSON.stringify(value) : String(value));
  for (const [name, value] of Object.entries(input)) {
    if (value === undefined || value === null) continue;
    for (const one of Array.isArray(value) ? value : [value]) out.append(name, text(one));
  }
  return out.toString();
}

/** The time zone this device is in, for what "today" means. Asked every time,
 * because people travel. */
export const zoneHere = (): string => Intl.DateTimeFormat().resolvedOptions().timeZone;

/** Asks the server once. Gives its answer if it is a good one, and otherwise
 * fails the way a `Wire` does. */
export async function ask(send: typeof fetch, address: string, init: RequestInit): Promise<Response> {
  let got: Response;
  try {
    got = await send(address, { credentials: 'same-origin', ...init, headers: { ...(init.headers as Record<string, string> | undefined), 'nbk-zone': zoneHere() } });
  } catch (e) {
    if (init.signal?.aborted) throw e;
    throw new Unreachable();
  }
  if (got.ok) return got;
  const said = (await got.json().catch(() => undefined)) as (Wrong & { prove?: boolean }) | undefined;
  if (said && typeof said === 'object' && 'error' in said) {
    const { prove, ...wrong } = said;
    throw new Problem(wrong, undefined, prove === true || wrong.error === 'prove');
  }
  // Not from us, but from something in between that cannot reach us.
  if ([502, 503, 504].includes(got.status)) throw new Unreachable();
  throw new Problem({ error: 'broken', why: `the server answered ${got.status}` });
}

export function httpWire(options: HttpOptions = {}): Wire {
  const base = options.base ?? '';
  const send: typeof fetch = options.fetch ?? ((...all) => fetch(...all));
  const every = options.every ?? 5_000;
  const beside = options.actAs === undefined ? {} : { act_as: options.actAs };

  // Whether there is an answer. Any answer counts, also a no.
  let there = true;
  const told = new Set<() => void>();
  const reached = (now: boolean) => {
    if (there === now) return;
    there = now;
    for (const tell of told) tell();
    seek(SOON);
  };
  let seeking: ReturnType<typeof setTimeout> | undefined;
  /** Asks until there is an answer. Everything that could wait is waiting by now,
   * so nobody else asks. The lasting connection does not tell either: it can
   * outlive the moment in which a request failed. */
  function seek(after: number) {
    clearTimeout(seeking);
    if (there || watching.size === 0) return;
    seeking = setTimeout(() => {
      run('me', {}).catch(() => {}).finally(() => seek(Math.min(after * 2, SELDOM)));
    }, after);
  }
  async function to(path: string, init: RequestInit): Promise<Response> {
    try {
      const got = await ask(send, base + path, init);
      reached(true);
      return got;
    } catch (e) {
      if (e instanceof Unreachable) reached(false);
      if (e instanceof Problem) reached(true);
      throw e;
    }
  }

  const run: Wire['run'] = async <O extends OpId>(op: O, input: Input<O>, { request, bytes, signal, onProgress }: RunOptions = {}) => {
    const all = { ...input, ...beside, request };
    if (bytes === undefined || OPERATIONS[op].body !== 'bytes_in') {
      // Whoever closes the window still says goodbye.
      const got = await to(`/v1/${op}`, { method: 'POST', body: JSON.stringify(all), signal: signal ?? null, keepalive: op === 'leave' || op === 'leave_call' });
      return (await got.json()) as Answer<O>;
    }
    const path = `/v1/${op}?${query(all)}`;
    if (bytes.size > LARGE && !options.whole) return (await inParts(path, bytes, signal, onProgress)) as Answer<O>;
    // Without a type of its own, a browser would add one.
    const got = await to(path, { method: 'POST', body: bytes, signal: signal ?? null });
    onProgress?.(bytes.size, bytes.size);
    return (await got.json()) as Answer<O>;
  };

  /** Sends something large. If the connection breaks, it asks how far it got
   * and goes on from there. */
  async function inParts(path: string, bytes: Blob, signal?: AbortSignal, onProgress?: RunOptions['onProgress']): Promise<unknown> {
    const first = await to(path, { method: 'POST', headers: { 'upload-complete': '?0', 'upload-length': String(bytes.size) }, signal: signal ?? null });
    const place = first.headers.get('location');
    if (!place) throw new Problem({ error: 'broken', why: 'the server did not say where to send the rest' });
    let [at, size, since, again] = [0, LARGE, Date.now(), 500];
    onProgress?.(0, bytes.size);
    try {
      for (;;) {
        const end = Math.min(at + size, bytes.size);
        const last = end === bytes.size;
        const started = Date.now();
        try {
          const headers = { 'content-type': 'application/partial-upload', 'upload-offset': String(at), 'upload-complete': last ? '?1' : '?0' };
          const got = await to(place, { method: 'PATCH', headers, body: bytes.slice(at, end), signal: signal ?? null });
          onProgress?.(end, bytes.size);
          if (last) return await got.json();
          at = end;
          [since, again] = [Date.now(), 500];
          size = Math.min(PART, Math.max(1 << 20, Math.round((size * PACE) / Math.max(Date.now() - started, 50))));
        } catch (e) {
          if (!(e instanceof Unreachable) || Date.now() - since > PATIENCE) throw e;
          await wait(again, signal);
          again = Math.min(again * 2, 10_000);
          const got = await to(place, { method: 'HEAD', signal: signal ?? null }).catch((e: unknown) => {
            if (e instanceof Unreachable) return undefined;
            throw e;
          });
          const kept = Number(got?.headers.get('upload-offset') ?? at);
          if (kept !== at) since = Date.now();
          at = kept;
          size = 1 << 20;
        }
      }
    } catch (e) {
      // Nobody will go on with it. If this does not arrive either, the server
      // throws it away by itself after a while.
      send(base + place, { method: 'DELETE', credentials: 'same-origin' }).catch(() => {});
      throw e;
    }
  }

  // For a network that does not let a lasting connection through: looks every few
  // seconds whether anything has happened, and says `behind` if so.
  function poll(input: Input<'watch'>, hear: (event: Event) => void, missed: boolean): () => void {
    // Who is there and what is typed only come over a lasting connection.
    if (input.on !== undefined && input.on.length > 0) return () => {};
    const stop = new AbortController();
    const { signal } = stop;
    const page = globalThis.document as Document | undefined;
    let after = input.after ?? undefined;
    let looking = false;
    const look = async (sure: boolean) => {
      if (looking || signal.aborted || (page?.hidden && !sure)) return;
      looking = true;
      const was = there;
      try {
        const { items, last, more, access } = await run('changes', { after, limit: 100 }, { signal });
        // Far behind is behind as well. What is new by then is asked for
        // before anybody is told, so nothing falls in between.
        after = more ? (await run('changes', {}, { signal })).last : last;
        if (!signal.aborted && (items.length > 0 || access || sure || !was)) hear({ type: 'behind' });
      } catch {
        // Whoever is signed out or offline hears so from what they do.
      } finally {
        looking = false;
      }
    };
    const timer = setInterval(() => look(false), every);
    const back = () => page?.hidden !== true && look(true);
    globalThis.addEventListener?.('focus', back, { signal });
    globalThis.addEventListener?.('online', back, { signal });
    globalThis.addEventListener?.('offline', () => reached(false), { signal });
    page?.addEventListener('visibilitychange', back, { signal });
    void look(missed);
    return () => {
      clearInterval(timer);
      stop.abort();
    };
  }

  const watching = new Set<{ input: Input<'watch'>; hear: (event: Event) => void; stop: () => void }>();
  let asking = false;
  function lasting(path: string): Socket {
    const at = new URL(base + path, globalThis.location?.href);
    at.protocol = at.protocol === 'https:' ? 'wss:' : 'ws:';
    return options.socket?.(at.href) ?? new WebSocket(at);
  }
  const line = openLine({
    // A browser sends no header of ours with this.
    open: () => lasting(`/v1/live?zone=${encodeURIComponent(zoneHere())}`),
    opened: () => reached(true),
    broke: () => run('me', {}).then(() => true, (e: unknown) => !(e instanceof Unreachable)),
    useless() {
      asking = true;
      line.close();
      // Something may have happened while it was tried.
      for (const one of watching) one.stop = poll(one.input, one.hear, true);
    },
  });
  /** What a browser knows about its window and its network. */
  let deaf = new AbortController();
  function listen() {
    deaf = new AbortController();
    const { signal } = deaf;
    const page = globalThis.document as Document | undefined;
    const wake = () => {
      if (page?.hidden === true) return;
      seek(0);
      if (!asking) line.wake();
    };
    globalThis.addEventListener?.('focus', wake, { signal });
    globalThis.addEventListener?.('online', wake, { signal });
    globalThis.addEventListener?.('offline', () => reached(false), { signal });
    page?.addEventListener('visibilitychange', wake, { signal });
  }

  return {
    run,
    address: (input, { download } = {}) => `${base}/v1/read?${query({ ...input, ...beside, download: download || undefined })}`,

    // Over one lasting connection. If that cannot be had here, by asking.
    watch(input, hear) {
      const one = { input: { ...input, ...beside }, hear, stop: () => {} };
      one.stop = asking ? poll(one.input, hear, false) : line.watch(one.input, hear);
      if (watching.size === 0) listen();
      watching.add(one);
      return () => {
        one.stop();
        watching.delete(one);
        if (watching.size > 0) return;
        deaf.abort();
        clearTimeout(seeking);
      };
    },

    text(input, hears) {
      if (asking) return undefined;
      const socket = lasting(`/v1/text?${query({ ...input, ...beside })}`);
      socket.onopen = hears.open;
      socket.onmessage = ({ data }) => hears.message(String(data));
      socket.onclose = hears.close;
      return {
        send: (text) => socket.readyState === OPEN && socket.send(text),
        close: () => socket.close(),
      };
    },

    program(input, hears) {
      const socket = lasting('/v1/program') as WebSocket;
      socket.binaryType = 'arraybuffer';
      const say = (what: object) => socket.readyState === OPEN && socket.send(JSON.stringify(what));
      let over: Parameters<typeof hears.over>[0] = {};
      let gone = false;
      socket.onopen = () => say({ ...input, ...beside });
      socket.onmessage = ({ data }) => {
        if (gone) return;
        if (typeof data !== 'string') return hears.bytes(new Uint8Array(data as ArrayBuffer));
        const said = JSON.parse(data) as { ready?: unknown; id?: string; note?: unknown; end?: boolean; over?: string; error?: Wrong & { prove?: boolean } };
        if (said.error) over = { problem: new Problem(said.error, undefined, said.error.error === 'prove') };
        else if (said.over !== undefined) over = { why: said.over };
        else if ('note' in said) hears.note(said.note);
        else if (said.end) hears.end?.();
        else if ('ready' in said) hears.open(said.ready, said.id ?? '');
      };
      socket.onclose = () => {
        if (gone) return;
        gone = true;
        hears.over(over);
      };
      return {
        send: (bytes) => { if (socket.readyState === OPEN) socket.send(bytes as Uint8Array<ArrayBuffer>); },
        note: (note) => void say({ note }),
        end: () => void say({ end: true }),
        // Whoever hangs up does not need to hear that it is over.
        close: () => { gone = true; socket.close(); },
        waiting: () => socket.bufferedAmount,
      };
    },

    online: {
      get: () => there,
      subscribe(tell) {
        told.add(tell);
        return () => told.delete(tell);
      },
    },
  };
}
